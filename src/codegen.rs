// Code generation: AST -> AT&T-syntax x86-64 assembly (SysV ABI).
// Expression evaluation uses a simple strategy: results go in rax, binary operations use the stack + rdi.

use crate::ast::*;
use crate::types::*;
pub use crate::types::Abi;
use std::collections::{BTreeSet, HashSet};
use std::fmt::Write;

const SYSV_ARGS: [&str; 6] = ["%rdi", "%rsi", "%rdx", "%rcx", "%r8", "%r9"];
const WIN64_ARGS: [&str; 4] = ["%rcx", "%rdx", "%r8", "%r9"];

fn node_refs(n: &Node, out: &mut HashSet<String>) {
    match &n.kind {
        NodeKind::Call { name, args, .. } => {
            out.insert(name.clone());
            for a in args {
                node_refs(a, out);
            }
        }
        NodeKind::CallInd { callee, args, .. } => {
            node_refs(callee, out);
            for a in args {
                node_refs(a, out);
            }
        }
        NodeKind::Global(name) | NodeKind::FuncAddr(name) => {
            out.insert(name.clone());
        }
        NodeKind::Assign { lhs, rhs } => {
            node_refs(lhs, out);
            node_refs(rhs, out);
        }
        NodeKind::Bin { lhs, rhs, .. } => {
            node_refs(lhs, out);
            node_refs(rhs, out);
        }
        NodeKind::Un { e, .. } => node_refs(e, out),
        NodeKind::Cast(e) | NodeKind::Deref(e) | NodeKind::Addr(e) => node_refs(e, out),
        NodeKind::Cond { c, a, b } => {
            node_refs(c, out);
            node_refs(a, out);
            node_refs(b, out);
        }
        NodeKind::Comma(a, b) => {
            node_refs(a, out);
            node_refs(b, out);
        }
        // Short-circuit operators keep their operands as plain nodes, so the
        // reachability scan has to walk them like any other binary operator;
        // missing this pruned every callee that only appeared on the right of
        // `&&` or `||` and broke the link with "undefined symbol".
        NodeKind::LogAnd(a, b) | NodeKind::LogOr(a, b) => {
            node_refs(a, out);
            node_refs(b, out);
        }
        NodeKind::StmtExpr { body, result } => {
            for s in body {
                stmt_refs(s, out);
            }
            if let Some(r) = result {
                node_refs(r, out);
            }
        }
        NodeKind::Member { base, .. } => node_refs(base, out),
        NodeKind::IncDec { e, .. } => node_refs(e, out),
        _ => {}
    }
}

fn stmt_refs(s: &Stmt, out: &mut HashSet<String>) {
    match s {
        Stmt::Expr(e) => node_refs(e, out),
        Stmt::Asm(a) => {
            for o in a.outputs.iter().chain(a.inputs.iter()) {
                if let Some(e) = &o.expr {
                    node_refs(e, out);
                }
            }
        }
        Stmt::Return(Some(e)) => node_refs(e, out),
        Stmt::If { c, t, e } => {
            node_refs(c, out);
            stmt_refs(t, out);
            if let Some(x) = e {
                stmt_refs(x, out);
            }
        }
        Stmt::While { c, body } => {
            node_refs(c, out);
            stmt_refs(body, out);
        }
        Stmt::DoWhile { body, c } => {
            stmt_refs(body, out);
            node_refs(c, out);
        }
        Stmt::For { init, cond, inc, body } => {
            if let Some(i) = init {
                stmt_refs(i, out);
            }
            if let Some(c) = cond {
                node_refs(c, out);
            }
            if let Some(x) = inc {
                node_refs(x, out);
            }
            stmt_refs(body, out);
        }
        Stmt::Block(list) => {
            for x in list {
                stmt_refs(x, out);
            }
        }
        Stmt::Switch { c, body, .. } => {
            node_refs(c, out);
            stmt_refs(body, out);
        }
        _ => {}
    }
}

pub struct Codegen {
    out: String,
    depth: i32,
    label: usize,
    brk: Vec<String>,
    cont: Vec<String>,
    ret_label: String,
    abi: Abi,
    cur_ret: Ty,
    cur_ret_slot: i64,
    sret_slots: Vec<i64>,
    sret_next: usize,
    nostdlib: bool,
    debug: bool,
    src_file: String,
    /// Frame offset where the `long double` temporary area starts, the number
    /// of slots handed out in the current statement, and the high-water mark
    /// used to size the frame.
    ld_base: i64,
    ld_next: i64,
    ld_max: i64,
    /// Names of the thread-local objects in this translation unit. Their
    /// addresses are not link-time constants, so every reference goes through
    /// the %fs segment instead of a %rip-relative address.
    tls: BTreeSet<String>,
}

impl Codegen {
    pub fn new(abi: Abi) -> Self {
        Codegen {
            out: String::new(),
            depth: 0,
            label: 0,
            brk: Vec::new(),
            cont: Vec::new(),
            ret_label: String::new(),
            abi,
            cur_ret: Ty::Int,
            cur_ret_slot: 0,
            sret_slots: Vec::new(),
            sret_next: 0,
            nostdlib: false,
            debug: false,
            src_file: String::new(),
            ld_base: 0,
            ld_next: 0,
            ld_max: 0,
            tls: BTreeSet::new(),
        }
    }

    /// Enable `-g` line info: emit `.file`/`.loc` directives carrying the
    /// source path and the line of each function's opening brace.
    pub fn set_debug(&mut self, file: &str) {
        self.debug = true;
        self.src_file = file.to_string();
    }

    /// Mark the output as freestanding: no runtime helper (e.g. the
    /// divide-by-zero trap) may be referenced, because the built-in libc is
    /// not linked.
    pub fn set_nostdlib(&mut self, v: bool) {
        self.nostdlib = v;
    }

    /// Frame address that receives the value of an aggregate-returning call
    fn next_sret_slot(&mut self) -> i64 {
        let off = self.sret_slots.get(self.sret_next).copied().unwrap_or(-64);
        self.sret_next += 1;
        off
    }

    fn arg_regs(&self) -> &'static [&'static str] {
        match self.abi {
            Abi::SysV | Abi::Darwin => &SYSV_ARGS,
            Abi::Win64 => &WIN64_ARGS,
            Abi::A64 | Abi::DarwinA64 => &[],
            Abi::I386 | Abi::Win32 | Abi::Arm7 => &[],
        }
    }

    /// Load arguments already pushed on the stack into registers / the call area.
    /// Stack slot layout: [total through total + (n-1-i)*8] is the i-th argument.
    fn place_args(
        &mut self,
        locs: &[ArgLoc],
        n: usize,
        total: usize,
        shadow: usize,
        variadic: bool,
    ) -> Result<(), String> {
        let regs = self.arg_regs();
        // Move stack arguments first, using r10 as a scratch so that parameter registers not yet loaded are not clobbered.
        for (idx, loc) in locs.iter().enumerate() {
            if let ArgLoc::Stack(j) = loc {
                let src = total + (n - 1 - idx) * 8;
                let dst = shadow + j * 8;
                if src != dst {
                    self.emit(format_args!("  mov {}(%rsp), %r10", src));
                    self.emit(format_args!("  mov %r10, {}(%rsp)", dst));
                }
            }
        }
        for (idx, loc) in locs.iter().enumerate() {
            let src = total + (n - 1 - idx) * 8;
            match loc {
                ArgLoc::Gp(r) => {
                    if *r >= regs.len() {
                        return Err("internal: integer register index out of range".to_string());
                    }
                    self.emit(format_args!("  mov {}(%rsp), {}", src, regs[*r]));
                }
                ArgLoc::Fp(k) => {
                    self.emit(format_args!("  movsd {}(%rsp), %xmm{}", src, k));
                }
                ArgLoc::Stack(_) => {}
            }
        }
        // Win64 variadic: float arguments must also be copied to the integer registers by the same position index.
        if variadic && self.abi == Abi::Win64 {
            for loc in locs {
                if let ArgLoc::Fp(k) = loc {
                    if *k < regs.len() {
                        self.emit(format_args!("  movq %xmm{}, {}", k, regs[*k]));
                    }
                }
            }
        }
        // Win64: the shadow slots are the argument home area a va_list walks
        // through, so the four argument registers must also be laid down at
        // rsp+0, +8, +16, +24 in argument order. This is what MSVC does, and it
        // makes __va_start(&ap, last) point at the first unnamed slot.
        if self.abi == Abi::Win64 {
            for r in 0..4usize.min(regs.len()) {
                self.emit(format_args!("  mov {}, {}(%rsp)", regs[r], r * 8));
            }
        }
        Ok(())
    }

    /// Win64 variadic slots are read back as 64-bit values, so integers
    /// narrower than a slot must be widened here; MSVC callers pass them
    /// sign- or zero-extended the same way.
    fn widen_vararg(&mut self, ty: &Ty) {
        if self.abi != Abi::Win64 || !ty.is_integer() || ty.bitint_width().is_some() {
            return;
        }
        let size = size_of(ty);
        if size >= 8 {
            return;
        }
        let signed = !ty.is_unsigned() && !matches!(ty, Ty::Ptr(_));
        let insn = match (size, signed) {
            (1, true) => "  movsbq %al, %rax",
            (2, true) => "  movswq %ax, %rax",
            (4, true) => "  movslq %eax, %rax",
            (1, false) => "  movzbl %al, %eax",
            (2, false) => "  movzwl %ax, %eax",
            (4, false) => "  movl %eax, %eax",
            _ => return,
        };
        self.w(insn);
    }

    fn w(&mut self, s: &str) {
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn emit(&mut self, args: std::fmt::Arguments) {
        let mut s = String::new();
        s.write_fmt(args).unwrap();
        self.w(&s);
    }

    fn new_label(&mut self) -> usize {
        self.label += 1;
        self.label
    }

    /// Emit the divide-by-zero check for a scalar Div/Mod. At this point the
    /// rhs (divisor) is in %rax and the lhs in %rdi. On zero, call the runtime
    /// helper, which writes an English diagnostic to fd 2 and exits 131. In
    /// freestanding mode the helper is not linked, so the check is omitted.
    fn emit_divzero_guard(&mut self) {
        if self.nostdlib {
            return;
        }
        let dz_ok = self.new_label();
        self.w("  test %rax, %rax");
        self.emit(format_args!("  jnz .L{}", dz_ok));
        self.w("  call __rcc_divzero");
        self.emit(format_args!(".L{}:", dz_ok));
    }

    fn push(&mut self) {
        self.w("  push %rax");
        self.depth += 1;
    }

    /// Push a 16-byte long double by value: the low half first, so the
    /// value lands in two stack slots in memory order.
    fn push_ld(&mut self) {
        self.w("  mov 0(%rax), %r10");
        self.w("  push %r10");
        self.w("  mov 8(%rax), %r10");
        self.w("  push %r10");
        self.depth += 2;
    }

    /// Push a 128-bit pair: low half (%rax) then high half (%rdx).
    fn push128(&mut self) {
        self.w("  push %rax");
        self.w("  push %rdx");
        self.depth += 2;
    }

    /// Produce a true/false value in %rax (floats are first reduced to 0/1, then cmp $0 as usual).
    fn gen_cond(&mut self, n: &Node) -> Result<(), String> {
        self.gen_expr(n)?;
        if n.ty.is_long_double() {
            // Compare against zero in the x87 stack; a NaN compares unequal,
            // which is what C requires of a truth test.
            self.w("  fldt (%rax)");
            self.w("  fldz");
            self.w("  fucomip %st(1), %st");
            self.w("  fstp %st(0)");
            self.w("  setne %al");
            self.w("  setp %cl");
            self.w("  or %cl, %al");
            self.w("  movzbl %al, %eax");
        }
        if n.ty.is_float() {
            self.w("  xorpd %xmm1, %xmm1");
            self.w("  comisd %xmm1, %xmm0");
            self.w("  setne %al");
            self.w("  setp %cl");
            self.w("  or %cl, %al");
            self.w("  movzbl %al, %eax");
        }
        Ok(())
    }

    fn push_xmm(&mut self) {
        self.w("  sub $8, %rsp");
        self.w("  movsd %xmm0, (%rsp)");
        self.depth += 1;
    }

    fn pop_xmm(&mut self, reg: &str) {
        self.emit(format_args!("  movsd (%rsp), {}", reg));
        self.w("  add $8, %rsp");
        self.depth -= 1;
    }

    fn pop(&mut self, reg: &str) {
        self.emit(format_args!("  pop {}", reg));
        self.depth -= 1;
    }

    pub fn gen_program(mut self, prog: &Program) -> Result<String, String> {
        for g in &prog.globals {
            if g.is_tls {
                if self.abi != Abi::SysV {
                    return Err(format!(
                        "thread-local storage is not implemented for this target ('{}')",
                        g.name
                    ));
                }
                self.tls.insert(g.name.clone());
            }
        }
        if self.debug && !self.src_file.is_empty() {
            let f = self.src_file.clone();
            self.emit(format_args!(".file \"{}\"", f));
        }
        self.w(".text");

        // Reachability pruning: only functions referenced from an externally
        // visible (non-static) entry point are emitted. Unreferenced static
        // inline bodies are neither codegen'd nor warned about.
        let mut reachable: HashSet<String> = HashSet::new();
        for f in &prog.funcs {
            if !f.is_static && !f.is_inline {
                reachable.insert(f.name.clone());
            }
        }
        let mut changed = true;
        while changed {
            changed = false;
            for f in &prog.funcs {
                if reachable.contains(&f.name) {
                    let mut refs = HashSet::new();
                    stmt_refs(&f.body, &mut refs);
                    for r in refs {
                        if !reachable.contains(&r) {
                            reachable.insert(r);
                            changed = true;
                        }
                    }
                }
            }
        }
        for f in &prog.funcs {
            if reachable.contains(&f.name) {
                self.gen_func(f)?;
            }
        }

        if !prog.strings.is_empty() {
            self.w(".section .rodata");
            let strings = prog.strings.clone();
            for (label, data) in &strings {
                self.emit(format_args!("{}:", label));
                let mut line = String::from("  .byte ");
                for (i, b) in data.iter().enumerate() {
                    if i > 0 {
                        line.push_str(", ");
                    }
                    line.push_str(&b.to_string());
                }
                self.w(&line);
            }
        }

        let globals = prog.globals.clone();
        for g in &globals {
            self.gen_global(g)?;
        }

        if self.abi == Abi::SysV {
            self.w(".section .note.GNU-stack,\"\",@progbits");
        }
        Ok(self.out)
    }

    fn gen_global(&mut self, g: &GlobalVar) -> Result<(), String> {
        let size = size_of(&g.ty).max(1);
        let align = align_of(&g.ty).max(1);

        match &g.init {
            None => {
                if g.is_extern {
                    return Ok(());
                }
                if g.is_tls {
                    self.w(".section .tbss,\"awT\",@nobits");
                    self.emit(format_args!(".type {}, @tls_object", g.name));
                } else {
                    self.w(".bss");
                }
                if !g.is_static {
                    self.emit(format_args!(".globl {}", g.name));
                }
                self.emit(format_args!(".balign {}", align));
                self.emit(format_args!("{}:", g.name));
                self.emit(format_args!("  .zero {}", size));
            }
            Some(init) => {
                if g.is_tls {
                    self.w(".section .tdata,\"awT\",@progbits");
                    self.emit(format_args!(".type {}, @tls_object", g.name));
                } else {
                    self.w(".data");
                }
                if !g.is_static {
                    self.emit(format_args!(".globl {}", g.name));
                }
                self.emit(format_args!(".balign {}", align));
                self.emit(format_args!("{}:", g.name));

                let mut items = init.items.clone();
                items.sort_by_key(|(off, _)| *off);
                let mut cursor = 0usize;
                for (off, item) in items {
                    if off > cursor {
                        self.emit(format_args!("  .zero {}", off - cursor));
                        cursor = off;
                    }
                    match item {
                        InitItem::Bytes(b) => {
                            if b.is_empty() {
                                continue;
                            }
                            let mut line = String::from("  .byte ");
                            for (i, v) in b.iter().enumerate() {
                                if i > 0 {
                                    line.push_str(", ");
                                }
                                line.push_str(&v.to_string());
                            }
                            self.w(&line);
                            cursor = off + b.len();
                        }
                        InitItem::Sym(s) => {
                            if self.tls.contains(&s) {
                                return Err(format!(
                                    "cannot take the address of the thread-local object '{}' in a static initializer",
                                    s
                                ));
                            }
                            self.emit(format_args!("  .quad {}", s));
                            cursor = off + 8;
                        }
                    }
                }
                if cursor < size {
                    self.emit(format_args!("  .zero {}", size - cursor));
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
        self.w(".text");
        if !f.is_static {
            self.emit(format_args!(".globl {}", f.name));
        }
        if self.abi == Abi::SysV {
            self.emit(format_args!(".type {}, @function", f.name));
        }
        if self.debug && f.line > 0 {
            self.emit(format_args!(".loc {}", f.line));
        }
        self.emit(format_args!("{}:", f.name));

        match self.abi {
            Abi::SysV | Abi::Darwin => {
                self.w("  push %rbp");
            }
            Abi::Win64 => {
                // Only the frame pointer is pushed, so the shadow slots sit at
                // rbp+16 and the first stack argument at rbp+48, exactly where
                // a Microsoft caller puts them. rdi/rsi are saved in the frame
                // right after the stack pointer is dropped.
                self.w("  push %rbp");
            }
            Abi::A64 | Abi::DarwinA64 => {
                return Err("internal: AArch64 must go through codegen_a64".to_string());
            }
            Abi::Arm7 => {
                return Err("internal: armv7 must go through codegen_arm".to_string());
            }
            Abi::I386 | Abi::Win32 => {
                self.w("  push %ebp");
            }
        }
        self.w("  mov %rsp, %rbp");
        let mut frame_need = f.stack_size.max(0) as usize;
        for off in &self.sret_slots {
            let end = (-*off) as usize;
            if end > frame_need {
                frame_need = end;
            }
        }
        // The frame also needs room for the long double temporaries, whose
        // count is only known after the body is generated, so the size is
        // patched in at the end of this function.
        self.ld_base = frame_need as i64;
        self.ld_next = 0;
        self.ld_max = 0;
        self.w("  sub $__RCC_FRAME__, %rsp");

        // Win64 keeps its two non-volatile argument registers in the frame.
        if self.abi == Abi::Win64 && f.saved_slot != 0 {
            self.emit(format_args!("  mov %rdi, {}(%rbp)", f.saved_slot));
            self.emit(format_args!("  mov %rsi, {}(%rbp)", f.saved_slot + 8));
        }

        // Win64 variadic entry: the caller passes the arguments in registers and
        // the callee owns the home slots. Spill all four integer registers so
        // that the unnamed arguments sit right after the named ones and
        // `__va_start` can walk memory.
        if self.abi == Abi::Win64 && f.variadic {
            for (i, r) in ["%rcx", "%rdx", "%r8", "%r9"].iter().enumerate() {
                self.emit(format_args!("  mov {}, {}(%rbp)", r, 16 + 8 * i));
            }
        }

        // Move register arguments to the stack: integers use GP registers, floats use xmm, each with its own index sequence.
        let sret = f.ret.is_byref() as usize;
        let mut ptypes: Vec<Ty> = Vec::new();
        if sret == 1 {
            ptypes.push(Ty::Ptr(Box::new(Ty::Void)));
        }
        ptypes.extend(f.params.iter().map(|p| p.1.clone()));
        let locs = plan_args(self.abi, &ptypes, false);
        let regs = self.arg_regs();
        // SysV variadic entry: save the argument registers into the frame block
        // and fill the descriptor that `va_start` copies into the caller's
        // va_list. The block is 24 bytes of descriptor followed by the 48-byte
        // integer area and the 128-byte floating area.
        if self.abi == Abi::SysV && f.variadic && f.va_slot != 0 {
            let base = f.va_slot;
            let mut gp_n = 0usize;
            let mut fp_n = 0usize;
            for l in locs.iter() {
                match l {
                    ArgLoc::Gp(r) => gp_n = gp_n.max(*r + 1),
                    ArgLoc::Fp(k) => fp_n = fp_n.max(*k + 1),
                    ArgLoc::Stack(_) => {}
                }
            }
            self.emit(format_args!("  lea {}(%rbp), %r11", base + 24));
            self.emit(format_args!("  movq %r11, {}(%rbp)", base + 16));
            for (i, r) in ["%rdi", "%rsi", "%rdx", "%rcx", "%r8", "%r9"].iter().enumerate() {
                self.emit(format_args!("  mov {}, {}(%r11)", r, 8 * i));
            }
            for k in 0..8 {
                self.emit(format_args!("  movsd %xmm{}, {}(%r11)", k, 48 + 16 * k));
            }
            self.emit(format_args!("  movl ${}, {}(%rbp)", 8 * gp_n, base));
            self.emit(format_args!("  movl ${}, {}(%rbp)", 48 + 16 * fp_n, base + 4));
            self.w("  lea 16(%rbp), %rax");
            self.emit(format_args!("  movq %rax, {}(%rbp)", base + 8));
        }
        if sret == 1 && f.ret_slot != 0 {
            match locs[0] {
                ArgLoc::Gp(r) => {
                    let src = regs.get(r).copied().unwrap_or("%rdi");
                    self.emit(format_args!("  mov {}, {}(%rbp)", src, f.ret_slot))
                }
                ArgLoc::Fp(_) => {}
                ArgLoc::Stack(k) => {
                    let src = self.abi.stack_arg_off_k(k);
                    self.w("  mov %rax, %rax");
                    self.emit(format_args!("  mov {}(%rbp), %rax", src));
                    self.emit(format_args!("  mov %rax, {}(%rbp)", f.ret_slot));
                }
            }
        }
        let mut li = sret;
        for (i, (off, ty)) in f.params.iter().enumerate() {
            if ty.is_byref() {
                // Structures arrive as a pointer to a caller-owned copy; the
                // callee keeps its own copy so that writes do not escape.
                // The copy uses %r10/%r11/%rax and the destination %rdi so that
                // rsi/rdx/rcx/r8/r9 still hold the parameters that follow.
                let size = size_of(ty);
                match locs[li] {
                    ArgLoc::Gp(r) => {
                        let src = regs.get(r).copied().unwrap_or("%rdi");
                        self.emit(format_args!("  mov {}, %r10", src));
                    }
                    ArgLoc::Fp(_) => continue,
                    ArgLoc::Stack(k) => {
                        let src = self.abi.stack_arg_off_k(k);
                        self.emit(format_args!("  mov {}(%rbp), %r10", src));
                    }
                }
                self.emit(format_args!("  lea {}(%rbp), %rdi", off));
                self.emit(format_args!("  mov ${}, %r11", size));
                let cp = self.new_label();
                self.emit(format_args!(".L{}:", cp));
                self.w("  movzbl (%r10), %eax");
                self.w("  mov %al, (%rdi)");
                self.w("  inc %r10");
                self.w("  inc %rdi");
                self.w("  dec %r11");
                self.emit(format_args!("  jnz .L{}", cp));
                li += 1;
                continue;
            }
            match locs[li] {
                // Stack arguments already live in the caller's frame; no copy is needed, but the slot index still advances.
                ArgLoc::Stack(_) => {}
                ArgLoc::Fp(k) => {
                    self.emit(format_args!("  movsd %xmm{}, {}(%rbp)", k, off));
                }
                ArgLoc::Gp(r) => {
                    self.emit(format_args!("  mov {}, %rax", regs[r]));
                    match ty {
                        Ty::Char => self.emit(format_args!("  movb %al, {}(%rbp)", off)),
                        Ty::Short => self.emit(format_args!("  movw %ax, {}(%rbp)", off)),
                        Ty::Int => self.emit(format_args!("  movl %eax, {}(%rbp)", off)),
                        Ty::BitInt(n) => match bitint_storage(*n) {
                            1 => self.emit(format_args!("  movb %al, {}(%rbp)", off)),
                            2 => self.emit(format_args!("  movw %ax, {}(%rbp)", off)),
                            4 => self.emit(format_args!("  movl %eax, {}(%rbp)", off)),
                            _ => self.emit(format_args!("  movq %rax, {}(%rbp)", off)),
                        },
                        Ty::Unsigned(t) => match &**t {
                            Ty::Char => self.emit(format_args!("  movb %al, {}(%rbp)", off)),
                            Ty::Short => self.emit(format_args!("  movw %ax, {}(%rbp)", off)),
                            Ty::Int => self.emit(format_args!("  movl %eax, {}(%rbp)", off)),
                            Ty::BitInt(n) => match bitint_storage(*n) {
                                1 => self.emit(format_args!("  movb %al, {}(%rbp)", off)),
                                2 => self.emit(format_args!("  movw %ax, {}(%rbp)", off)),
                                4 => self.emit(format_args!("  movl %eax, {}(%rbp)", off)),
                                _ => self.emit(format_args!("  movq %rax, {}(%rbp)", off)),
                            },
                            _ => self.emit(format_args!("  movq %rax, {}(%rbp)", off)),
                        },
                        Ty::Long | Ty::Ptr(_) => {
                            self.emit(format_args!("  movq %rax, {}(%rbp)", off))
                        }
                        _ => {
                            return Err(format!(
                                "'{}' has an aggregate parameter (pass-by-value unsupported)",
                                f.name
                            ))
                        }
                    }
                }
            }
            li += if ty.is_int128() { 2 } else { 1 };
        }

        self.ret_label = format!(".L.return.{}", f.name);
        self.gen_stmt(&f.body)?;

        let rl = self.ret_label.clone();
        self.emit(format_args!("{}:", rl));
        self.w("  mov %rbp, %rsp");
        match self.abi {
            Abi::SysV | Abi::Darwin => {
                self.w("  pop %rbp");
            }
            Abi::Win64 => {
                if f.saved_slot != 0 {
                    self.emit(format_args!("  mov {}(%rbp), %rdi", f.saved_slot));
                    self.emit(format_args!("  mov {}(%rbp), %rsi", f.saved_slot + 8));
                }
                self.w("  pop %rbp");
            }
            Abi::A64 | Abi::DarwinA64 | Abi::Arm7 => {}
            Abi::I386 | Abi::Win32 => {
                self.w("  pop %ebp");
            }
        }
        self.w("  ret");
        let need = self.ld_base as usize + self.ld_max as usize * 16;
        let total = align_to(need, 16);
        let repl = if total > 0 {
            format!("  sub ${}, %rsp", total)
        } else {
            String::new()
        };
        self.out = self.out.replacen("  sub $__RCC_FRAME__, %rsp", &repl, 1);
        Ok(())
    }

    /// Hand out a 16-byte frame slot that holds one `long double` temporary.
    /// Slots are recycled per statement, so the count only has to cover the
    /// deepest single expression.
    fn ld_alloc(&mut self) -> i64 {
        let off = -(self.ld_base + 16 * (self.ld_next + 1));
        self.ld_next += 1;
        if self.ld_next > self.ld_max {
            self.ld_max = self.ld_next;
        }
        off
    }

    /// Copy the 16-byte object whose address is in %rax into a temp slot and
    /// leave the slot address in %rax.
    fn ld_to_slot(&mut self, slot: i64) {
        self.w("  mov %rax, %rsi");
        self.emit(format_args!("  lea {}(%rbp), %rdi", slot));
        self.w("  mov $16, %ecx");
        self.w("  rep movsb");
        self.emit(format_args!("  lea {}(%rbp), %rax", slot));
    }

    /// Pop the x87 stack top into a temp slot and leave its address in %rax.
    fn ld_fstp_slot(&mut self, slot: i64) -> i64 {
        self.emit(format_args!("  fstpt {}(%rbp)", slot));
        self.emit(format_args!("  lea {}(%rbp), %rax", slot));
        slot
    }

    // ---------- Addresses & loads/stores ----------

    /// Load the address of a named object into %rax. A thread-local object has
    /// no fixed address: the offset from the thread pointer is a link-time
    /// constant, so the pointer is built at run time from %fs:0.
    fn global_addr(&mut self, name: &str) {
        if self.tls.contains(name) {
            self.w("  mov %fs:0, %rax");
            self.emit(format_args!("  lea {}@tpoff(%rax), %rax", name));
        } else {
            self.emit(format_args!("  lea {}(%rip), %rax", name));
        }
    }

    fn gen_addr(&mut self, n: &Node) -> Result<(), String> {
        match &n.kind {
            NodeKind::Local(off) => {
                self.emit(format_args!("  lea {}(%rbp), %rax", off));
                Ok(())
            }
            NodeKind::Global(name) => {
                self.global_addr(name);
                Ok(())
            }
            NodeKind::Str(label) => {
                self.emit(format_args!("  lea {}(%rip), %rax", label));
                Ok(())
            }
            NodeKind::FuncAddr(name) => {
                self.emit(format_args!("  lea {}(%rip), %rax", name));
                Ok(())
            }
            NodeKind::Deref(e) => self.gen_expr(e),
            NodeKind::Member { base, offset } => {
                // A structure valued expression (a call result, an assignment,
                // ...) already yields its address in rax
                if base.ty.is_aggregate() && !is_lvalue_node(base) {
                    self.gen_expr(base)?;
                } else {
                    self.gen_addr(base)?;
                }
                if *offset != 0 {
                    self.emit(format_args!("  add ${}, %rax", offset));
                }
                Ok(())
            }
            _ => Err("internal: expression is not addressable".to_string()),
        }
    }

    fn load(&mut self, ty: &Ty) -> Result<(), String> {
        match ty {
            Ty::Char => self.w("  movsbq (%rax), %rax"),
            Ty::Short => self.w("  movswq (%rax), %rax"),
            Ty::Int => self.w("  movslq (%rax), %rax"),
            Ty::Long | Ty::Ptr(_) => self.w("  mov (%rax), %rax"),
            Ty::Double => self.w("  movsd (%rax), %xmm0"),
            // The value model for long double is the address of a 16-byte
            // object, the same as an aggregate, so loading is a no-op.
            Ty::LongDouble => {}
            Ty::BitInt(n) => match bitint_storage(*n) {
                1 => self.w("  movsbq (%rax), %rax"),
                2 => self.w("  movswq (%rax), %rax"),
                4 => self.w("  movslq (%rax), %rax"),
                _ => self.w("  mov (%rax), %rax"),
            },
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.w("  movzbl (%rax), %eax"),
                Ty::Short => self.w("  movzwl (%rax), %eax"),
                Ty::Int => self.w("  movl (%rax), %eax"),
                Ty::BitInt(n) => match bitint_storage(*n) {
                    1 => self.w("  movzbl (%rax), %eax"),
                    2 => self.w("  movzwl (%rax), %eax"),
                    4 => self.w("  movl (%rax), %eax"),
                    _ => self.w("  mov (%rax), %rax"),
                },
                _ => self.w("  mov (%rax), %rax"),
            },
            Ty::Array(..) | Ty::Struct(_) | Ty::Union(_) | Ty::Func(_) | Ty::Void => {}
            Ty::Int128 | Ty::Unsigned128 => {
                // 128-bit pair: low half in %rax, high half in %rdx.
                self.w("  mov %rax, %rcx");
                self.w("  mov (%rcx), %rax");
                self.w("  mov 8(%rcx), %rdx");
            }
        }
        Ok(())
    }

    /// An assignment leaves the stored value in %rax, and the C type of that
    /// value is the destination type: narrow signed values must be sign
    /// extended so that a later 64-bit comparison or arithmetic sees the
    /// negative number instead of its zero-filled low half.
    fn extend_value(&mut self, ty: &Ty) {
        if ty.is_float() || ty.is_aggregate() || ty.is_int128() {
            return;
        }
        let signed = !ty.is_unsigned();
        match size_of(ty) {
            1 => {
                if signed {
                    self.w("  movsbq %al, %rax");
                } else {
                    self.w("  movzbl %al, %eax");
                }
            }
            2 => {
                if signed {
                    self.w("  movswq %ax, %rax");
                } else {
                    self.w("  movzwl %ax, %eax");
                }
            }
            4 => {
                if signed {
                    self.w("  movslq %eax, %rax");
                } else {
                    self.w("  mov %eax, %eax");
                }
            }
            _ => {}
        }
    }

    fn store(&mut self, ty: &Ty) -> Result<(), String> {
        match ty {
            Ty::Char => self.w("  mov %al, (%rdi)"),
            Ty::Short => self.w("  mov %ax, (%rdi)"),
            Ty::Int => self.w("  mov %eax, (%rdi)"),
            Ty::Long | Ty::Ptr(_) => self.w("  mov %rax, (%rdi)"),
            Ty::Double => self.w("  movsd %xmm0, (%rdi)"),
            Ty::BitInt(n) => match bitint_storage(*n) {
                1 => self.w("  mov %al, (%rdi)"),
                2 => self.w("  mov %ax, (%rdi)"),
                4 => self.w("  mov %eax, (%rdi)"),
                _ => self.w("  mov %rax, (%rdi)"),
            },
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.w("  mov %al, (%rdi)"),
                Ty::Short => self.w("  mov %ax, (%rdi)"),
                Ty::Int => self.w("  mov %eax, (%rdi)"),
                Ty::BitInt(n) => match bitint_storage(*n) {
                    1 => self.w("  mov %al, (%rdi)"),
                    2 => self.w("  mov %ax, (%rdi)"),
                    4 => self.w("  mov %eax, (%rdi)"),
                    _ => self.w("  mov %rax, (%rdi)"),
                },
                _ => self.w("  mov %rax, (%rdi)"),
            },
            Ty::Struct(_) | Ty::Union(_) => {
                let sz = size_of(ty);
                self.w("  mov %rax, %rsi");
                self.emit(format_args!("  mov ${}, %rcx", sz));
                self.w("  rep movsb");
            }
            Ty::LongDouble => {
                // The value is the address of a 16-byte object; copy it whole.
                self.w("  mov %rax, %rsi");
                self.w("  mov $16, %ecx");
                self.w("  rep movsb");
            }
            Ty::Int128 | Ty::Unsigned128 => {
                // address in %rdi; low in %rax, high in %rdx.
                self.w("  mov %rax, (%rdi)");
                self.w("  mov %rdx, 8(%rdi)");
            }
            _ => return Err("cannot store to this type".to_string()),
        }
        Ok(())
    }

    /// 128-bit binary op on the register pair: result low in %rax, high in
    /// %rdx. Operand A (lhs) lands in %r8 (low) / %rdi (high); operand B
    /// (rhs) in %rax (low) / %rdx (high) before the op.
    fn gen_bin128(
        &mut self,
        op: &BinOp,
        lhs: &Node,
        rhs: &Node,
        n: &Node,
    ) -> Result<(), String> {
        self.gen_expr(lhs)?;
        self.push128();
        self.gen_expr(rhs)?;
        self.pop("%rdi"); // A high
        self.pop("%r8"); // A low
        if !rhs.ty.is_int128() {
            // Promote the 64-bit right operand to the 128 pair: sign-extend when
            // the right side is a signed integer, otherwise zero-extend.
            if !rhs.ty.is_unsigned() && rhs.ty.is_integer() {
                let neg = self.new_label();
                let done = self.new_label();
                self.w("  test %rax, %rax");
                self.emit(format_args!("  js .L{}", neg));
                self.w("  xor %edx, %edx");
                self.emit(format_args!("  jmp .L{}", done));
                self.emit(format_args!(".L{}:", neg));
                self.w("  mov $-1, %rdx");
                self.emit(format_args!(".L{}:", done));
            } else {
                self.w("  xor %edx, %edx");
            }
        }
        let uns = lhs.ty.is_unsigned() || rhs.ty.is_unsigned();
        match op {
            BinOp::Add => {
                self.w("  add %rax, %r8");
                self.w("  adc %rdx, %rdi");
                self.w("  mov %r8, %rax");
                self.w("  mov %rdi, %rdx");
            }
            BinOp::Sub => {
                self.w("  sub %rax, %r8");
                self.w("  sbb %rdx, %rdi");
                self.w("  mov %r8, %rax");
                self.w("  mov %rdi, %rdx");
            }
            BinOp::BitAnd => {
                self.w("  and %rax, %r8");
                self.w("  and %rdx, %rdi");
                self.w("  mov %r8, %rax");
                self.w("  mov %rdi, %rdx");
            }
            BinOp::BitOr => {
                self.w("  or %rax, %r8");
                self.w("  or %rdx, %rdi");
                self.w("  mov %r8, %rax");
                self.w("  mov %rdi, %rdx");
            }
            BinOp::BitXor => {
                self.w("  xor %rax, %r8");
                self.w("  xor %rdx, %rdi");
                self.w("  mov %r8, %rax");
                self.w("  mov %rdi, %rdx");
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le => {
                if matches!(op, BinOp::Eq) {
                    self.w("  cmp %rax, %r8");
                    self.w("  sete %al");
                    self.w("  cmp %rdx, %rdi");
                    self.w("  sete %cl");
                    self.w("  and %cl, %al");
                    self.w("  movzbl %al, %eax");
                    self.w("  xor %edx, %edx");
                    return Ok(());
                }
                if matches!(op, BinOp::Ne) {
                    self.w("  cmp %rax, %r8");
                    self.w("  setne %al");
                    self.w("  cmp %rdx, %rdi");
                    self.w("  setne %cl");
                    self.w("  or %cl, %al");
                    self.w("  movzbl %al, %eax");
                    self.w("  xor %edx, %edx");
                    return Ok(());
                }
                // Ordering: high halves decide first; equal high halves fall
                // through to the low halves. Parser never emits Gt/Ge. `Le`
                // (= `<=`) accepts equality, `Lt` does not.
                let alo = "%r8";
                let ahi = "%rdi";
                let blo = "%rax";
                let bhi = "%rdx";
                let le = matches!(op, BinOp::Le);
                let below = self.new_label();
                let false_l = self.new_label();
                let end_l = self.new_label();
                let (jb, ja) = if uns { ("jb", "ja") } else { ("jl", "jg") };
                let ja_lo = if uns { "ja" } else { "jg" };
                self.emit(format_args!("  cmp {}, {}", bhi, ahi));
                self.emit(format_args!("  {} .L{}", jb, below));
                self.emit(format_args!("  {} .L{}", ja, false_l));
                self.emit(format_args!("  cmp {}, {}", blo, alo));
                self.emit(format_args!("  {} .L{}", jb, below));
                self.emit(format_args!("  {} .L{}", ja_lo, false_l));
                // Halves equal: true only for `<=`.
                self.emit(format_args!("  jmp .L{}", if le { below } else { false_l }));
                self.emit(format_args!(".L{}:", below));
                self.w("  mov $1, %rax");
                self.emit(format_args!("  jmp .L{}", end_l));
                self.emit(format_args!(".L{}:", false_l));
                self.w("  xor %eax, %eax");
                self.emit(format_args!(".L{}:", end_l));
                self.w("  xor %edx, %edx");
            }
            BinOp::Mul => {
                if uns {
                    // A=r8 (lo_a), B=rdi (hi_a), C=rax (lo_b), D=rdx (hi_b).
                    // Low 128 = A*C + (A*D)<<64 + (B*C)<<64; B*D sits above 128.
                    self.w("  mov %rax, %r9");
                    self.w("  mov %rdx, %r10");
                    self.w("  mov %r8, %rax");
                    self.w("  mul %r9"); // p0 = A*C -> rdx:rax
                    self.w("  mov %rax, %r11");
                    self.w("  mov %rdx, %rsi");
                    self.w("  mov %r8, %rax");
                    self.w("  mul %r10"); // p1 = A*D
                    self.w("  add %rax, %rsi");
                    self.w("  mov %rdi, %rax");
                    self.w("  mul %r9"); // p2 = B*C
                    self.w("  add %rax, %rsi");
                    self.w("  mov %r11, %rax");
                    self.w("  mov %rsi, %rdx");
                } else {
                    // Signed 128 multiply: take two's-complement magnitudes,
                    // run the unsigned four-product, negate the result when the
                    // operand signs differ.
                    let na = self.new_label();
                    let nb = self.new_label();
                    let nr = self.new_label();
                    // signA in r12, signB in r13 (high-half bit 63).
                    self.w("  mov %rdi, %r12");
                    self.w("  shr $63, %r12");
                    self.w("  mov %rdx, %r13");
                    self.w("  shr $63, %r13");
                    // Negate A when negative: (lo,hi) = ~(lo,hi) + 1.
                    self.w("  test %r12, %r12");
                    self.emit(format_args!("  jz .L{}", na));
                    self.w("  not %r8");
                    self.w("  not %rdi");
                    self.w("  add $1, %r8");
                    self.w("  adc $0, %rdi");
                    self.emit(format_args!(".L{}:", na));
                    // Negate B when negative.
                    self.w("  test %r13, %r13");
                    self.emit(format_args!("  jz .L{}", nb));
                    self.w("  not %rax");
                    self.w("  not %rdx");
                    self.w("  add $1, %rax");
                    self.w("  adc $0, %rdx");
                    self.emit(format_args!(".L{}:", nb));
                    // Unsigned four-product on the magnitudes.
                    self.w("  mov %rax, %r9");
                    self.w("  mov %rdx, %r10");
                    self.w("  mov %r8, %rax");
                    self.w("  mul %r9");
                    self.w("  mov %rax, %r11");
                    self.w("  mov %rdx, %rsi");
                    self.w("  mov %r8, %rax");
                    self.w("  mul %r10");
                    self.w("  add %rax, %rsi");
                    self.w("  mov %rdi, %rax");
                    self.w("  mul %r9");
                    self.w("  add %rax, %rsi");
                    self.w("  mov %r11, %rax");
                    self.w("  mov %rsi, %rdx");
                    // Correct the result sign.
                    self.w("  xor %r13, %r12");
                    self.w("  test %r12, %r12");
                    self.emit(format_args!("  jz .L{}", nr));
                    self.w("  not %rax");
                    self.w("  not %rdx");
                    self.w("  add $1, %rax");
                    self.w("  adc $0, %rdx");
                    self.emit(format_args!(".L{}:", nr));
                }
            }
            BinOp::Shl => {
                self.w("  mov %rax, %r9");
                self.w("  mov %r9, %rcx");
                let ge = self.new_label();
                let done = self.new_label();
                let zero = self.new_label();
                self.emit(format_args!("  cmp $128, %r9"));
                self.emit(format_args!("  jae .L{}", zero));
                self.emit(format_args!("  cmp $64, %r9"));
                self.emit(format_args!("  jae .L{}", ge));
                // n < 64: hi = hi<<n | lo>>(64-n); lo = lo<<n
                self.w("  mov %rdi, %rdx");
                self.w("  shl %cl, %rdx");
                self.w("  mov %r8, %rsi");
                self.w("  mov $64, %rax");
                self.w("  sub %r9, %rax");
                self.w("  mov %rax, %rcx");
                self.w("  shr %cl, %rsi");
                self.w("  or %rsi, %rdx");
                self.w("  mov %r8, %rax");
                self.w("  mov %r9, %rcx");
                self.w("  shl %cl, %rax");
                self.emit(format_args!("  jmp .L{}", done));
                self.emit(format_args!(".L{}:", ge));
                self.w("  sub $64, %r9");
                self.w("  xor %eax, %eax");
                self.w("  mov %r8, %rdx");
                self.w("  mov %r9, %rcx");
                self.w("  shl %cl, %rdx");
                self.emit(format_args!("  jmp .L{}", done));
                self.emit(format_args!(".L{}:", zero));
                self.w("  xor %eax, %eax");
                self.w("  xor %edx, %edx");
                self.emit(format_args!(".L{}:", done));
            }
            BinOp::Shr => {
                self.w("  mov %rax, %r9");
                self.w("  mov %r9, %rcx");
                let ge = self.new_label();
                let done = self.new_label();
                let big = self.new_label();
                self.emit(format_args!("  cmp $128, %r9"));
                self.emit(format_args!("  jae .L{}", big));
                self.emit(format_args!("  cmp $64, %r9"));
                self.emit(format_args!("  jae .L{}", ge));
                // n < 64: lo = lo>>n | hi<<(64-n); hi = hi>>n (arith or logical)
                self.w("  mov %r8, %rax");
                self.w("  shr %cl, %rax");
                self.w("  mov %rax, %r11");
                self.w("  mov %rdi, %rdx");
                if uns {
                    self.w("  shr %cl, %rdx");
                } else {
                    self.w("  sar %cl, %rdx");
                }
                self.w("  mov %rdi, %rsi");
                self.w("  mov $64, %rax");
                self.w("  sub %r9, %rax");
                self.w("  mov %rax, %rcx");
                self.w("  shl %cl, %rsi");
                self.w("  or %rsi, %r11");
                self.w("  mov %r11, %rax");
                self.emit(format_args!("  jmp .L{}", done));
                self.emit(format_args!(".L{}:", ge));
                self.w("  sub $64, %r9");
                self.w("  mov %rdi, %rax");
                self.w("  mov %r9, %rcx");
                if uns {
                    self.w("  shr %cl, %rax");
                } else {
                    self.w("  sar %cl, %rax");
                }
                self.w("  xor %edx, %edx");
                self.emit(format_args!("  jmp .L{}", done));
                self.emit(format_args!(".L{}:", big));
                if uns {
                    self.w("  xor %eax, %eax");
                    self.w("  xor %edx, %edx");
                } else {
                    // Arithmetic shift by >=128: all-ones when negative, else zero.
                    let neg = self.new_label();
                    self.w("  test %rdi, %rdi");
                    self.emit(format_args!("  js .L{}", neg));
                    self.w("  xor %eax, %eax");
                    self.w("  xor %edx, %edx");
                    self.emit(format_args!("  jmp .L{}", done));
                    self.emit(format_args!(".L{}:", neg));
                    self.w("  mov $-1, %rax");
                    self.w("  mov $-1, %rdx");
                }
                self.emit(format_args!(".L{}:", done));
            }
            BinOp::Div | BinOp::Mod => {
                if self.abi == Abi::Win64 {
                    return Err(
                        "__int128 division not supported on this target: Win64 has no hidden sret register in rdi; the helper would need an rcx sret slot, int args in rdx/r8/r9/stack, and a helper compiled under the Win64 aggregate-return convention".to_string(),
                    );
                }
                // SysV: hidden sret pointer in %rdi; limbs rsi=nh, rdx=nl,
                // rcx=dh, r8=dl. The helper writes {qh,ql,rh,rl} to the slot.
                let helper = if uns { "__rcc_udiv128" } else { "__rcc_sdiv128" };
                // Save B then A. After the four pushes the top-down slots are
                // Ahi, Alo, Bhi, Blo; a 32-byte result slot is reserved below.
                self.w("  push %rax");
                self.w("  push %rdx");
                self.w("  push %r8");
                self.w("  push %rdi");
                self.depth += 4;
                self.w("  sub $32, %rsp");
                self.depth += 4;
                self.w("  mov %rsp, %rdi");
                self.w("  mov 32(%rsp), %rsi"); // nh = Ahi
                self.w("  mov 40(%rsp), %rdx"); // nl = Alo
                self.w("  mov 48(%rsp), %rcx"); // dh = Bhi
                self.w("  mov 56(%rsp), %r8"); // dl = Blo
                self.emit(format_args!("  call {}", helper));
                if matches!(op, BinOp::Div) {
                    self.w("  mov 8(%rsp), %rax"); // ql
                    self.w("  mov 0(%rsp), %rdx"); // qh
                } else {
                    self.w("  mov 24(%rsp), %rax"); // rl
                    self.w("  mov 16(%rsp), %rdx"); // rh
                }
                self.w("  add $32, %rsp");
                self.w("  add $32, %rsp");
                self.depth -= 8;
            }
            _ => {
                return Err(format!(
                    "__int128 {:?} not supported on x64 yet",
                    op
                ))
            }
        }
        Ok(())
    }

    /// 80-bit binary operation. Both operands are materialized as 16-byte
    /// objects, loaded onto the x87 stack and combined there; the result is a
    /// fresh temporary whose address ends up in %rax.
    fn gen_bin_ld(&mut self, op: &BinOp, lhs: &Node, rhs: &Node) -> Result<(), String> {
        self.gen_expr(lhs)?;
        let a = self.ld_alloc();
        self.ld_to_slot(a);
        self.gen_expr(rhs)?;
        let b = self.ld_alloc();
        self.ld_to_slot(b);
        self.emit(format_args!("  fldt {}(%rbp)", a));
        self.emit(format_args!("  fldt {}(%rbp)", b));
        match op {
            BinOp::Add => {
                self.w("  faddp");
                let r = self.ld_alloc();
                self.ld_fstp_slot(r);
            }
            BinOp::Sub => {
                // st(1) - st(0) is lhs - rhs
                self.w("  fsubrp");
                let r = self.ld_alloc();
                self.ld_fstp_slot(r);
            }
            BinOp::Mul => {
                self.w("  fmulp");
                let r = self.ld_alloc();
                self.ld_fstp_slot(r);
            }
            BinOp::Div => {
                self.w("  fdivrp");
                let r = self.ld_alloc();
                self.ld_fstp_slot(r);
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le => {
                // With st(0) = rhs and st(1) = lhs, fucomip sets the flags for
                // rhs - lhs, so the ordered comparisons read as greater-than.
                self.w("  fucomip %st(1), %st");
                self.w("  fstp %st(0)");
                match op {
                    BinOp::Eq => {
                        self.w("  sete %al");
                        self.w("  setnp %cl");
                        self.w("  and %cl, %al");
                    }
                    BinOp::Ne => {
                        self.w("  setne %al");
                        self.w("  setp %cl");
                        self.w("  or %cl, %al");
                    }
                    BinOp::Lt => self.w("  seta %al"),
                    _ => self.w("  setae %al"),
                }
                self.w("  movzbl %al, %eax");
            }
            _ => {
                return Err(format!(
                    "operator not supported for long double (only + - * / and comparisons): {:?}",
                    op
                ))
            }
        }
        Ok(())
    }

    fn cast_to(&mut self, dst: &Ty, src: &Ty) -> Result<(), String> {
        // 80-bit long double keeps its value in memory, so every conversion
        // below routes the value through a frame slot and the x87 stack.
        if dst.is_long_double() {
            if src.is_long_double() {
                return Ok(());
            }
            if src.is_int128() {
                return Err(
                    "conversion from a 128-bit integer to long double is not implemented"
                        .to_string(),
                );
            }
            let slot = self.ld_alloc();
            if src.is_float() {
                self.emit(format_args!("  movsd %xmm0, {}(%rbp)", slot));
                self.emit(format_args!("  fldl {}(%rbp)", slot));
                self.emit(format_args!("  fstpt {}(%rbp)", slot));
                self.emit(format_args!("  lea {}(%rbp), %rax", slot));
                return Ok(());
            }
            if !(src.is_integer() || src.is_ptr()) {
                return Err(format!("cannot convert {} to long double", src.describe()));
            }
            if src.is_unsigned() && size_of(src) == 8 {
                // A 64-bit unsigned value above 2^63 reads as negative through
                // fildq; halve it with the low bit folded in, then double the
                // x87 result, which is exact.
                self.w("  mov %rax, %rdx");
                self.w("  and $1, %edx");
                self.w("  shr $1, %rax");
                self.w("  or %rdx, %rax");
                self.emit(format_args!("  mov %rax, {}(%rbp)", slot));
                self.emit(format_args!("  fildq {}(%rbp)", slot));
                self.w("  fadd %st(0), %st(0)");
            } else {
                self.emit(format_args!("  mov %rax, {}(%rbp)", slot));
                self.emit(format_args!("  fildq {}(%rbp)", slot));
            }
            self.emit(format_args!("  fstpt {}(%rbp)", slot));
            self.emit(format_args!("  lea {}(%rbp), %rax", slot));
            return Ok(());
        }
        if src.is_long_double() {
            if dst.is_int128() {
                return Err(
                    "conversion from long double to a 128-bit integer is not implemented"
                        .to_string(),
                );
            }
            let slot = self.ld_alloc();
            if dst.is_float() {
                self.w("  fldt (%rax)");
                self.emit(format_args!("  fstpl {}(%rbp)", slot));
                self.emit(format_args!("  movsd {}(%rbp), %xmm0", slot));
                return Ok(());
            }
            // Truncate toward zero regardless of the rounding mode.
            self.w("  fldt (%rax)");
            self.emit(format_args!("  fisttpll {}(%rbp)", slot));
            self.emit(format_args!("  mov {}(%rbp), %rax", slot));
            self.truncate_to(dst);
            return Ok(());
        }
        if dst.is_float() && src.is_float() {
            return Ok(());
        }
        if dst.is_float() {
            // int -> double. Every width below 64 bits fits in a positive
            // int64 once zero extended, so cvtsi2sd is exact; a 64-bit
            // unsigned value above 2^63 would be read as negative, so it is
            // halved with the low bit folded in first and the result doubled.
            if matches!(src, Ty::Unsigned(t) if matches!(**t, Ty::Long)) {
                self.w("  mov %rax, %rdx");
                self.w("  and $1, %edx");
                self.w("  shr $1, %rax");
                self.w("  or %rdx, %rax");
                self.w("  cvtsi2sd %rax, %xmm0");
                self.w("  addsd %xmm0, %xmm0");
                return Ok(());
            }
            self.w("  cvtsi2sd %rax, %xmm0");
            return Ok(());
        }
        if src.is_float() {
            // double -> int (truncating)
            self.w("  cvttsd2si %xmm0, %rax");
            self.truncate_to(dst);
            return Ok(());
        }
        if src.is_int128() && dst.is_int128() {
            return Ok(());
        }
        if src.is_int128() && !dst.is_int128() {
            // Truncate to the low half; the high half in %rdx is discarded.
            self.truncate_to(dst);
            return Ok(());
        }
        if !src.is_int128() && dst.is_int128() {
            // Widen a 64-bit value to the pair; zero or sign-extend the high.
            if matches!(dst, Ty::Int128) {
                let neg = self.new_label();
                let done = self.new_label();
                self.w("  test %rax, %rax");
                self.emit(format_args!("  js .L{}", neg));
                self.w("  xor %edx, %edx");
                self.emit(format_args!("  jmp .L{}", done));
                self.emit(format_args!(".L{}:", neg));
                self.w("  mov $-1, %rdx");
                self.emit(format_args!(".L{}:", done));
            } else {
                self.w("  xor %edx, %edx");
            }
            return Ok(());
        }
        if dst.is_ptr() || src.is_ptr() || dst.is_integer() {
            self.truncate_to(dst);
        }
        Ok(())
    }

    fn truncate_to(&mut self, ty: &Ty) {
        match ty {
            Ty::Char => self.w("  movsbl %al, %eax"),
            Ty::Short => self.w("  movswl %ax, %eax"),
            Ty::Int => self.w("  movslq %eax, %rax"),
            Ty::BitInt(n) => self.trunc_bitint(*n, true),
            Ty::Unsigned(t) => match &**t {
                Ty::Char => self.w("  movzbl %al, %eax"),
                Ty::Short => self.w("  movzwl %ax, %eax"),
                Ty::Int => self.w("  mov %eax, %eax"),
                Ty::BitInt(n) => self.trunc_bitint(*n, false),
                _ => {}
            },
            _ => {}
        }
    }

    /// Truncate %rax to the N-bit value of `_BitInt(N)` (or its unsigned form).
    /// signed=true sign-extends bit N-1, signed=false zero-fills above bit N-1.
    fn trunc_bitint(&mut self, n: u32, signed: bool) {
        if n >= 64 {
            return; // full 64-bit width: no truncation needed
        }
        if signed {
            let shift = 64 - n;
            self.emit(format_args!("  shl ${}, %rax", shift));
            self.emit(format_args!("  sar ${}, %rax", shift));
        } else {
            let mask = (1u64 << n) - 1;
            self.emit(format_args!("  movabs ${}, %rcx", mask));
            self.w("  and %rcx, %rax");
        }
    }

    // ---------- Expressions ----------

    fn gen_expr(&mut self, n: &Node) -> Result<(), String> {
        match &n.kind {
            NodeKind::Num(v) => {
                self.emit(format_args!("  movabs ${}, %rax", v));
                if n.ty.is_int128() {
                    self.w("  xor %edx, %edx");
                }
                if let Some(bw) = n.ty.bitint_width() {
                    self.trunc_bitint(bw, !n.ty.is_unsigned());
                }
            }
            NodeKind::Float(v) => {
                if n.ty.is_long_double() {
                    // Materialize the 80-bit constant in a frame slot and yield
                    // its address, which is the value model for long double.
                    let slot = self.ld_alloc();
                    let enc = f64_to_x87(*v);
                    let lo = u64::from_le_bytes([
                        enc[0], enc[1], enc[2], enc[3], enc[4], enc[5], enc[6], enc[7],
                    ]);
                    let hi = u16::from_le_bytes([enc[8], enc[9]]);
                    self.emit(format_args!("  movabs ${}, %rax", lo as i64));
                    self.emit(format_args!("  mov %rax, {}(%rbp)", slot));
                    self.emit(format_args!("  movq $0, {}(%rbp)", slot + 8));
                    self.emit(format_args!("  movw ${}, {}(%rbp)", hi, slot + 8));
                    self.emit(format_args!("  lea {}(%rbp), %rax", slot));
                    return Ok(());
                }
                self.emit(format_args!("  movabs ${}, %rax", v.to_bits() as i64));
                self.w("  movq %rax, %xmm0");
            }
            NodeKind::Str(label) => {
                self.emit(format_args!("  lea {}(%rip), %rax", label));
            }
            NodeKind::Local(off) => {
                self.emit(format_args!("  lea {}(%rbp), %rax", off));
                self.load(&n.ty)?;
            }
            NodeKind::Global(name) => {
                self.global_addr(name);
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
                // A VLA allocation moves rsp, so the destination address must
                // be computed afterwards; nothing may sit on the stack across it
                if let NodeKind::Call { name, .. } = &rhs.kind {
                    if name == "__rcc_vla" {
                        self.gen_expr(rhs)?;
                        self.push();
                        self.gen_addr(lhs)?;
                        self.w("  mov %rax, %rdi");
                        self.pop("%rax");
                        self.store(&lhs.ty)?;
                        return Ok(());
                    }
                }
                // A destination kept in a stack slot across a call is not
                // re-executable: after setjmp returns a second time (via
                // longjmp) that slot has been reused by the call. The address
                // of a plain local or global has no side effects, so for a
                // call on the right-hand side it is computed afterwards and
                // nothing is left on the stack across the call.
                let stable_dest =
                    matches!(lhs.kind, NodeKind::Local(_) | NodeKind::Global(_));
                if stable_dest && matches!(rhs.kind, NodeKind::Call { .. }) {
                    self.gen_expr(rhs)?;
                    if lhs.ty.is_float() != rhs.ty.is_float()
                        || lhs.ty.is_long_double()
                        || rhs.ty.is_long_double()
                        || lhs.ty.is_int128()
                        || rhs.ty.is_int128()
                    {
                        self.cast_to(&lhs.ty, &rhs.ty)?;
                    }
                    if lhs.ty.is_float() {
                        self.gen_addr(lhs)?;
                        self.w("  mov %rax, %rdi");
                    } else {
                        self.w("  mov %rax, %r11");
                        self.gen_addr(lhs)?;
                        self.w("  mov %rax, %rdi");
                        self.w("  mov %r11, %rax");
                    }
                    if let Some(bw) = lhs.ty.bitint_width() {
                        self.trunc_bitint(bw, !lhs.ty.is_unsigned());
                    }
                    self.store(&lhs.ty)?;
                    if lhs.ty.is_byref() {
                        self.w("  mov %rdi, %rax");
                    } else {
                        self.extend_value(&lhs.ty);
                    }
                    return Ok(());
                }
                self.gen_addr(lhs)?;
                self.push();
                self.gen_expr(rhs)?;
                if lhs.ty.is_float() != rhs.ty.is_float()
                    || lhs.ty.is_long_double()
                    || rhs.ty.is_long_double()
                    || lhs.ty.is_int128()
                    || rhs.ty.is_int128()
                {
                    self.cast_to(&lhs.ty, &rhs.ty)?;
                }
                self.pop("%rdi");
                if let Some(bw) = lhs.ty.bitint_width() {
                    self.trunc_bitint(bw, !lhs.ty.is_unsigned());
                }
                self.store(&lhs.ty)?;
                if lhs.ty.is_byref() {
                    self.w("  mov %rdi, %rax");
                } else {
                    self.extend_value(&lhs.ty);
                }
            }
            NodeKind::Cast(e) => {
                self.gen_expr(e)?;
                self.cast_to(&n.ty, &e.ty)?;
                if let Some(bw) = n.ty.bitint_width() {
                    self.trunc_bitint(bw, !n.ty.is_unsigned());
                }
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
                self.w("  cmp $0, %rax");
                self.emit(format_args!("  je .L.else.{}", l_else));
                self.gen_expr(a)?;
                self.emit(format_args!("  jmp .L.end.{}", l_end));
                self.emit(format_args!(".L.else.{}:", l_else));
                self.gen_expr(b)?;
                self.emit(format_args!(".L.end.{}:", l_end));
            }
            NodeKind::LogAnd(a, b) => {
                let l_false = self.new_label();
                let l_end = self.new_label();
                self.gen_cond(a)?;
                self.w("  cmp $0, %rax");
                self.emit(format_args!("  je .L.false.{}", l_false));
                self.gen_cond(b)?;
                self.w("  cmp $0, %rax");
                self.emit(format_args!("  je .L.false.{}", l_false));
                self.w("  mov $1, %eax");
                self.emit(format_args!("  jmp .L.end.{}", l_end));
                self.emit(format_args!(".L.false.{}:", l_false));
                self.w("  mov $0, %eax");
                self.emit(format_args!(".L.end.{}:", l_end));
            }
            NodeKind::LogOr(a, b) => {
                let l_true = self.new_label();
                let l_end = self.new_label();
                self.gen_cond(a)?;
                self.w("  cmp $0, %rax");
                self.emit(format_args!("  jne .L.true.{}", l_true));
                self.gen_cond(b)?;
                self.w("  cmp $0, %rax");
                self.emit(format_args!("  jne .L.true.{}", l_true));
                self.w("  mov $0, %eax");
                self.emit(format_args!("  jmp .L.end.{}", l_end));
                self.emit(format_args!(".L.true.{}:", l_true));
                self.w("  mov $1, %eax");
                self.emit(format_args!(".L.end.{}:", l_end));
            }
            NodeKind::Unreachable => {
                // UB if reached; emit a trap so a bad path faults loudly.
                self.w("  ud2");
            }
            NodeKind::Un { op, e } => {
                if e.ty.is_long_double() {
                    self.gen_expr(e)?;
                    match op {
                        UnOp::Neg => {
                            self.w("  fldt (%rax)");
                            self.w("  fchs");
                            let slot = self.ld_alloc();
                            self.ld_fstp_slot(slot);
                            return Ok(());
                        }
                        UnOp::Not => {
                            self.w("  fldt (%rax)");
                            self.w("  fldz");
                            self.w("  fucomip %st(1), %st");
                            self.w("  fstp %st(0)");
                            self.w("  sete %al");
                            self.w("  setnp %cl");
                            self.w("  and %cl, %al");
                            self.w("  movzbl %al, %eax");
                            return Ok(());
                        }
                        UnOp::BitNot => {
                            return Err(
                                "operator ~ is not defined for long double".to_string()
                            )
                        }
                    }
                }
                self.gen_expr(e)?;
                if n.ty.is_float() || e.ty.is_float() {
                    match op {
                        UnOp::Neg => {
                            self.w("  movabs $0x8000000000000000, %rax");
                            self.w("  movq %rax, %xmm1");
                            self.w("  xorpd %xmm1, %xmm0");
                        }
                        UnOp::Not => {
                            self.w("  xorpd %xmm1, %xmm1");
                            self.w("  comisd %xmm1, %xmm0");
                            self.w("  sete %al");
                            self.w("  setnp %cl");
                            self.w("  and %cl, %al");
                            self.w("  movzbl %al, %eax");
                        }
                        UnOp::BitNot => return Err("operator ~ is not defined for floating point".to_string()),
                    }
                    return Ok(());
                }
                if n.ty.is_int128() {
                    match op {
                        UnOp::Neg => {
                            self.w("  not %rax");
                            self.w("  not %rdx");
                            self.w("  add $1, %rax");
                            self.w("  adc $0, %rdx");
                        }
                        UnOp::BitNot => {
                            self.w("  not %rax");
                            self.w("  not %rdx");
                        }
                        UnOp::Not => {
                            self.w("  or %rdx, %rax");
                            self.w("  cmp $0, %rax");
                            self.w("  sete %al");
                            self.w("  movzbl %al, %eax");
                            self.w("  xor %edx, %edx");
                        }
                    }
                    return Ok(());
                }
                match op {
                    UnOp::Neg => self.w("  neg %rax"),
                    UnOp::BitNot => self.w("  not %rax"),
                    UnOp::Not => {
                        self.w("  cmp $0, %rax");
                        self.w("  sete %al");
                        self.w("  movzbl %al, %eax");
                    }
                }
            }
            NodeKind::IncDec { e, inc, prefix } => {
                if e.ty.is_long_double() {
                    // ±1.0 in the x87 stack: fld1 then add/sub, stored straight
                    // back to the lvalue.
                    self.gen_addr(e)?;
                    self.push();
                    let old = self.ld_alloc();
                    self.w("  mov (%rsp), %rax");
                    self.ld_to_slot(old);
                    self.emit(format_args!("  fldt {}(%rbp)", old));
                    self.w("  fld1");
                    if *inc {
                        self.w("  faddp");
                    } else {
                        self.w("  fsubrp");
                    }
                    self.pop("%rdi");
                    self.w("  fstpt (%rdi)");
                    if *prefix {
                        self.w("  mov %rdi, %rax");
                    } else {
                        self.emit(format_args!("  lea {}(%rbp), %rax", old));
                    }
                    return Ok(());
                }
                if e.ty.is_float() {
                    // ++/-- on double: treat as ±1.0.
                    self.gen_addr(e)?;
                    self.push();
                    self.load(&e.ty)?;
                    self.w("  movsd %xmm0, %xmm2");
                    self.emit(format_args!("  movabs ${}, %rax", 1.0f64.to_bits() as i64));
                    self.w("  movq %rax, %xmm1");
                    if *inc {
                        self.w("  addsd %xmm1, %xmm0");
                    } else {
                        self.w("  subsd %xmm1, %xmm0");
                    }
                    self.pop("%rdi");
                    self.store(&e.ty)?;
                    if !*prefix {
                        self.w("  movsd %xmm2, %xmm0");
                    }
                    return Ok(());
                }
                self.gen_addr(e)?;
                self.push();
                self.load(&e.ty)?;
                self.w("  mov %rax, %r8");
                let step = match &e.ty {
                    Ty::Ptr(_) | Ty::Array(..) => size_of(&e.ty.decay().pointee()).max(1) as i64,
                    _ => 1,
                };
                if *inc {
                    self.emit(format_args!("  add ${}, %rax", step));
                } else {
                    self.emit(format_args!("  sub ${}, %rax", step));
                }
                self.pop("%rdi");
                self.store(&e.ty)?;
                if !*prefix {
                    self.w("  mov %r8, %rax");
                }
            }
            NodeKind::Bin { op, lhs, rhs } => {
                if lhs.ty.is_long_double() || rhs.ty.is_long_double() {
                    return self.gen_bin_ld(op, lhs, rhs);
                }
                if lhs.ty.is_float() || rhs.ty.is_float() {
                    self.gen_expr(lhs)?;
                    self.push_xmm();
                    self.gen_expr(rhs)?;
                    self.w("  movsd %xmm0, %xmm1");
                    self.pop_xmm("%xmm0");
                    match op {
                        BinOp::Add => self.w("  addsd %xmm1, %xmm0"),
                        BinOp::Sub => self.w("  subsd %xmm1, %xmm0"),
                        BinOp::Mul => self.w("  mulsd %xmm1, %xmm0"),
                        BinOp::Div => self.w("  divsd %xmm1, %xmm0"),
                        BinOp::Eq => {
                            self.w("  comisd %xmm1, %xmm0");
                            self.w("  sete %al");
                            self.w("  setnp %cl");
                            self.w("  and %cl, %al");
                            self.w("  movzbl %al, %eax");
                        }
                        BinOp::Ne => {
                            self.w("  comisd %xmm1, %xmm0");
                            self.w("  setne %al");
                            self.w("  setp %cl");
                            self.w("  or %cl, %al");
                            self.w("  movzbl %al, %eax");
                        }
                        BinOp::Lt => {
                            self.w("  comisd %xmm1, %xmm0");
                            self.w("  setb %al");
                            self.w("  movzbl %al, %eax");
                        }
                        BinOp::Le => {
                            self.w("  comisd %xmm1, %xmm0");
                            self.w("  setbe %al");
                            self.w("  movzbl %al, %eax");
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
                if lhs.ty.is_int128() || rhs.ty.is_int128() {
                    return self.gen_bin128(op, lhs, rhs, n);
                }
                self.gen_expr(lhs)?;
                self.push();
                self.gen_expr(rhs)?;
                self.pop("%rdi");
                // Unsigned semantics: logical shift right, unsigned division/modulo, unsigned comparison.
                let uns = lhs.ty.is_unsigned() || rhs.ty.is_unsigned() || n.ty.is_unsigned();
                let ushr = lhs.ty.is_unsigned();
                match op {
                    BinOp::Add => self.w("  add %rdi, %rax"),
                    BinOp::Sub => {
                        self.w("  sub %rax, %rdi");
                        self.w("  mov %rdi, %rax");
                    }
                    BinOp::Mul => {
                        self.w("  imul %rdi, %rax");
                        // 32-bit C arithmetic truncates the product to int width;
                        // clear the upper 32 bits that the 64-bit imul leaves in place.
                        let mul32 = match n.ty {
                            Ty::Int => true,
                            Ty::Unsigned(ref u) => matches!(**u, Ty::Int),
                            _ => false,
                        };
                        if mul32 {
                            self.w("  mov %eax, %eax");
                        }
                    }
                    BinOp::Div => {
                        self.emit_divzero_guard();
                        self.w("  mov %rax, %rcx");
                        self.w("  mov %rdi, %rax");
                        if uns {
                            self.w("  xor %edx, %edx");
                            self.w("  div %rcx");
                        } else {
                            self.w("  cqo");
                            self.w("  idiv %rcx");
                        }
                    }
                    BinOp::Mod => {
                        self.emit_divzero_guard();
                        self.w("  mov %rax, %rcx");
                        self.w("  mov %rdi, %rax");
                        if uns {
                            self.w("  xor %edx, %edx");
                            self.w("  div %rcx");
                        } else {
                            self.w("  cqo");
                            self.w("  idiv %rcx");
                        }
                        self.w("  mov %rdx, %rax");
                    }
                    BinOp::Eq => {
                        self.w("  cmp %rax, %rdi");
                        self.w("  sete %al");
                        self.w("  movzbl %al, %eax");
                    }
                    BinOp::Ne => {
                        self.w("  cmp %rax, %rdi");
                        self.w("  setne %al");
                        self.w("  movzbl %al, %eax");
                    }
                    BinOp::Lt => {
                        self.w("  cmp %rax, %rdi");
                        self.w(if uns { "  setb %al" } else { "  setl %al" });
                        self.w("  movzbl %al, %eax");
                    }
                    BinOp::Le => {
                        self.w("  cmp %rax, %rdi");
                        self.w(if uns { "  setbe %al" } else { "  setle %al" });
                        self.w("  movzbl %al, %eax");
                    }
                    BinOp::BitAnd => self.w("  and %rdi, %rax"),
                    BinOp::BitOr => self.w("  or %rdi, %rax"),
                    BinOp::BitXor => self.w("  xor %rdi, %rax"),
                    BinOp::Shl => {
                        self.w("  mov %rax, %rcx");
                        self.w("  mov %rdi, %rax");
                        self.w("  shl %cl, %rax");
                    }
                    BinOp::Shr => {
                        self.w("  mov %rax, %rcx");
                        self.w("  mov %rdi, %rax");
                        self.w(if ushr { "  shr %cl, %rax" } else { "  sar %cl, %rax" });
                    }
                }
                // _BitInt arithmetic wraps to N bits after every operation.
                if let Some(bw) = n.ty.bitint_width() {
                    self.trunc_bitint(bw, !n.ty.is_unsigned());
                }
            }
            NodeKind::FuncAddr(name) => {
                self.emit(format_args!("  lea {}(%rip), %rax", name));
            }
            NodeKind::CallInd {
                callee,
                args,
                ret,
                variadic,
            } => {
                let has_sret = ret.is_byref();
                let n = args.len();
                let arg_tys: Vec<Ty> = args.iter().map(|a| a.ty.clone()).collect();
                let mut all_tys: Vec<Ty> = Vec::new();
                if has_sret {
                    all_tys.push(Ty::Ptr(Box::new(Ty::Void)));
                }
                all_tys.extend(arg_tys.iter().cloned());
                let locs = plan_args(self.abi, &all_tys, *variadic && self.abi == Abi::SysV);
                let stack_args = locs
                    .iter()
                    .filter(|l| matches!(l, ArgLoc::Stack(_)))
                    .count();
                // Compute and push the function address first, then the arguments (evaluating arguments clobbers registers).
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

                let sret_off = if has_sret {
                    let o = self.next_sret_slot();
                    self.emit(format_args!("  lea {}(%rbp), %rax", o));
                    self.push();
                    o
                } else {
                    0
                };
                let ntotal = locs.len();

                for a in args {
                    self.gen_expr(a)?;
                    if *variadic {
                        self.widen_vararg(&a.ty);
                    }
                    if *variadic && self.abi == Abi::SysV && a.ty.is_long_double() {
                        self.push_ld();
                    } else if a.ty.is_float() {
                        self.push_xmm();
                    } else if a.ty.is_int128() {
                        self.push128();
                    } else {
                        self.push();
                    }
                }
                let shadow = self.abi.shadow();
                let mut total = shadow + stack_args * 8;
                if (self.depth + (total / 8) as i32) % 2 != 0 {
                    total += 8;
                }
                if total > 0 {
                    self.emit(format_args!("  sub ${}, %rsp", total));
                }
                self.place_args(&locs, ntotal, total, shadow, *variadic)?;
                // The function address sits above the arguments.
                let addr_off = total + ntotal * 8;
                self.emit(format_args!("  mov {}(%rsp), %r11", addr_off));
                let fcnt = locs.iter().filter(|l| matches!(l, ArgLoc::Fp(_))).count();
                self.emit(format_args!("  mov ${}, %al", fcnt));
                self.w("  call *%r11");
                if total > 0 {
                    self.emit(format_args!("  add ${}, %rsp", total));
                }
                self.emit(format_args!("  add ${}, %rsp", (ntotal + 1) * 8));
                self.depth -= (ntotal + 1) as i32;
                if has_sret {
                    self.emit(format_args!("  lea {}(%rbp), %rax", sret_off));
                } else {
                    self.extend_value(ret);
                }
            }
            NodeKind::Call {
                name,
                args,
                ret,
                variadic,
            } => {
                // Variable length array: reserve the storage inline so the
                // frame pointer stays valid and the area survives the
                // declaration statement
                if name == "__rcc_vla" && args.len() == 1 {
                    self.gen_expr(&args[0])?;
                    self.emit(format_args!("  add $15, %rax"));
                    self.emit(format_args!("  and $-16, %rax"));
                    self.emit(format_args!("  sub %rax, %rsp"));
                    self.emit(format_args!("  mov %rsp, %rax"));
                    return Ok(());
                }
                // Built-in math: sqrt / fabs go straight through SSE, no libm needed.
                if args.len() == 1 && args[0].ty.is_float() {
                    if name == "sqrt" {
                        self.gen_expr(&args[0])?;
                        self.w("  sqrtsd %xmm0, %xmm0");
                        return Ok(());
                    }
                    if name == "fabs" {
                        self.gen_expr(&args[0])?;
                        self.emit(format_args!("  movabs ${}, %rax", 0x7FFF_FFFF_FFFF_FFFFi64));
                        self.w("  movq %rax, %xmm1");
                        self.w("  andpd %xmm1, %xmm0");
                        return Ok(());
                    }
                }
                let has_sret = ret.is_byref();
                let n = args.len();
                let arg_tys: Vec<Ty> = args.iter().map(|a| a.ty.clone()).collect();
                let mut all_tys: Vec<Ty> = Vec::new();
                if has_sret {
                    all_tys.push(Ty::Ptr(Box::new(Ty::Void)));
                }
                all_tys.extend(arg_tys.iter().cloned());
                let locs = plan_args(self.abi, &all_tys, *variadic && self.abi == Abi::SysV);
                let stack_args = locs
                    .iter()
                    .filter(|l| matches!(l, ArgLoc::Stack(_)))
                    .count();

                let sret_off = if has_sret {
                    let o = self.next_sret_slot();
                    self.emit(format_args!("  lea {}(%rbp), %rax", o));
                    self.push();
                    o
                } else {
                    0
                };
                let ntotal = locs.len();

                for a in args {
                    self.gen_expr(a)?;
                    if *variadic {
                        self.widen_vararg(&a.ty);
                    }
                    if *variadic && self.abi == Abi::SysV && a.ty.is_long_double() {
                        self.push_ld();
                    } else if a.ty.is_float() {
                        self.push_xmm();
                    } else if a.ty.is_int128() {
                        self.push128();
                    } else {
                        self.push();
                    }
                }

                let shadow = self.abi.shadow();
                let mut total = shadow + stack_args * 8;
                if (self.depth + (total / 8) as i32) % 2 != 0 {
                    total += 8;
                }
                if total > 0 {
                    self.emit(format_args!("  sub ${}, %rsp", total));
                }

                self.place_args(&locs, ntotal, total, shadow, *variadic)?;
                let fcnt = locs.iter().filter(|l| matches!(l, ArgLoc::Fp(_))).count();
                self.emit(format_args!("  mov ${}, %al", fcnt));
                self.emit(format_args!("  call {}", name));

                if total > 0 {
                    self.emit(format_args!("  add ${}, %rsp", total));
                }
                if ntotal > 0 {
                    self.emit(format_args!("  add ${}, %rsp", ntotal * 8));
                }
                self.depth -= ntotal as i32;
                if has_sret {
                    self.emit(format_args!("  lea {}(%rbp), %rax", sret_off));
                } else {
                    // The ABI only guarantees the low half of a narrow integer
                    // return value, so sign extend it before anything compares
                    // the result as a full 64-bit word.
                    self.extend_value(ret);
                }
            }
        }
        Ok(())
    }

    // ---------- Statements ----------

    fn gen_asm(&mut self, a: &AsmStmt) -> Result<(), String> {
        let t = a.template.to_ascii_lowercase();
        if t.contains("bsf") || t.contains("bsr") {
            self.gen_asm_scan(a)
        } else {
            self.gen_asm_generic(a)
        }
    }

    /// bsf/bsr one-scratch-register scan (original stage support, kept verbatim).
    fn gen_asm_scan(&mut self, a: &AsmStmt) -> Result<(), String> {
        let out = &a.outputs[0];
        let out_node = out
            .expr
            .as_ref()
            .ok_or_else(|| "internal: asm output operand has no expression".to_string())?;
        let inp = a.inputs.first();
        let t = a.template.to_ascii_lowercase();
        let is_bsr = t.contains("bsr");
        let is_32 = matches!(out_node.ty, Ty::Int)
            || matches!(&out_node.ty, Ty::Unsigned(u) if matches!(**u, Ty::Int));
        if let Some(inp) = inp {
            if let Some(e) = &inp.expr {
                self.gen_expr(e)?;
            }
        }
        // Scan family in-place on the rax scratch register.
        let (ins64, ins32) = if is_bsr {
            ("bsrq", "bsrl")
        } else {
            ("bsfq", "bsfl")
        };
        if is_32 {
            self.emit(format_args!("  {} %eax, %eax", ins32));
        } else {
            self.emit(format_args!("  {} %rax, %rax", ins64));
        }
        // Write the result back to the output place (address in rdi, value in rax).
        self.push();
        self.gen_addr(out_node)?;
        self.push();
        self.pop("%rdi");
        self.pop("%rax");
        self.store(&out_node.ty)?;
        Ok(())
    }

    /// Render an lvalue as a direct modrm memory operand text (no scratch reg
    /// forced for the address). Returns the AT&T memory operand.
    fn mem_text(&mut self, n: &Node) -> Result<String, String> {
        match &n.kind {
            NodeKind::Local(off) => Ok(format!("{}(%rbp)", off)),
            NodeKind::Global(name) if self.tls.contains(name) => {
                Ok(format!("%fs:{}@tpoff", name))
            }
            NodeKind::Global(name) | NodeKind::Str(name) | NodeKind::FuncAddr(name) => {
                Ok(format!("{}(%rip)", name))
            }
            NodeKind::Member { base, offset } => {
                self.gen_addr(base)?;
                if *offset == 0 {
                    Ok("(%rax)".to_string())
                } else {
                    Ok(format!("{}(%rax)", offset))
                }
            }
            NodeKind::Deref(e) => {
                self.gen_expr(e)?;
                Ok("(%rax)".to_string())
            }
            _ => Err("internal: asm operand is not addressable".to_string()),
        }
    }

    /// Generic inline-asm operand binder: substitute `%0 %1 ...` placeholders,
    /// bind register / memory / immediate operands, save and restore declared
    /// clobbers, and write register outputs back to their lvalue.
    fn gen_asm_generic(&mut self, a: &AsmStmt) -> Result<(), String> {
        let pool = ["%rdx", "%rcx", "%rsi", "%rdi", "%r8", "%r9"];
        let mut texts: Vec<String> = Vec::new();
        let mut kinds: Vec<&str> = Vec::new();
        let mut out_reg: Option<&str> = None;
        let mut out_node: Option<&Node> = None;
        let mut pi = 0usize;

        let next_reg = |pi: &mut usize| -> &str {
            let r = pool[(*pi).min(pool.len() - 1)];
            *pi += 1;
            r
        };

        // Outputs first (placeholder indices start at 0).
        for op in &a.outputs {
            let expr = op
                .expr
                .as_ref()
                .ok_or_else(|| "internal: asm output has no expression".to_string())?;
            let c = op.constraint.trim();
            let core = c.trim_matches('=').trim_matches('+').trim_matches('&');
            if core.contains('m') && !core.contains('r') {
                let mt = self.mem_text(expr)?;
                texts.push(mt);
                kinds.push("mem");
            } else if core.contains('r') || core.contains('g') {
                let reg = next_reg(&mut pi);
                // Preload the output register with its current value so
                // read-write (`+r`) and matching (`"0"`) operands observe it.
                self.gen_expr(expr)?;
                self.emit(format_args!("  mov %rax, {}", reg));
                texts.push(reg.to_string());
                kinds.push("reg");
                if out_reg.is_none() {
                    out_reg = Some(reg);
                    out_node = Some(expr);
                }
            } else {
                return Err(format!(
                    "asm constraint '{}' is not supported on this target",
                    c
                ));
            }
        }

        // Inputs.
        for op in &a.inputs {
            let c = op.constraint.trim();
            if c == "0" {
                let r = out_reg
                    .ok_or_else(|| "internal: matching constraint '0' with no output".to_string())?;
                texts.push(r.to_string());
                kinds.push("reg");
                continue;
            }
            let expr = op
                .expr
                .as_ref()
                .ok_or_else(|| "internal: asm input has no expression".to_string())?;
            let core = c.trim_matches('=').trim_matches('+').trim_matches('&');
            if core.contains('m') && !core.contains('r') {
                let mt = self.mem_text(expr)?;
                texts.push(mt);
                kinds.push("mem");
            } else if core.contains('r') || core.contains('g') {
                self.gen_expr(expr)?;
                let reg = next_reg(&mut pi);
                self.emit(format_args!("  mov %rax, {}", reg));
                texts.push(reg.to_string());
                kinds.push("reg");
            } else if core.contains('I') {
                match &expr.kind {
                    NodeKind::Num(v) => texts.push(format!("${}", v)),
                    _ => {
                        self.gen_expr(expr)?;
                        texts.push("%rax".to_string());
                    }
                }
                kinds.push("imm");
            } else {
                return Err(format!(
                    "asm constraint '{}' is not supported on this target",
                    c
                ));
            }
        }

        // Save declared clobbers around the block. The caller-saved pool
        // (rax, rcx, rdx, rsi, rdi, r8-r11) and the non-frame callee-saved
        // registers (rbx, r12-r15) are pushed before and popped after. rbp is
        // the frame pointer and is rejected here.
        let mut saved: Vec<&str> = Vec::new();
        for cl in &a.clobbers {
            let reg = match cl.trim() {
                "rax" | "%rax" => "%rax",
                "rcx" | "%rcx" => "%rcx",
                "rdx" | "%rdx" => "%rdx",
                "rsi" | "%rsi" => "%rsi",
                "rdi" | "%rdi" => "%rdi",
                "r8" | "%r8" => "%r8",
                "r9" | "%r9" => "%r9",
                "r10" | "%r10" => "%r10",
                "r11" | "%r11" => "%r11",
                "rbx" | "%rbx" => "%rbx",
                "r12" | "%r12" => "%r12",
                "r13" | "%r13" => "%r13",
                "r14" | "%r14" => "%r14",
                "r15" | "%r15" => "%r15",
                "rbp" | "%rbp" => {
                    return Err("asm clobber 'rbp' is not supported: it holds the frame pointer".to_string())
                }
                other => {
                    return Err(format!(
                        "asm clobber '{}' is not supported on this target",
                        other
                    ))
                }
            };
            self.w(&format!("  push {}", reg));
            saved.push(reg);
        }

        // Split template into statements and substitute placeholders.
        for chunk in a.template.split(|ch| ch == ';' || ch == '\n') {
            let chunk = chunk.trim();
            if chunk.is_empty() {
                continue;
            }
            let mut line = chunk.to_string();
            for (k, txt) in texts.iter().enumerate() {
                line = line.replace(&format!("%{}", k), txt);
            }
            self.w(&format!("  {}", line));
        }

        for reg in saved.iter().rev() {
            self.w(&format!("  pop {}", reg));
        }

        // Write a register output back to its lvalue. Address goes in %rdi,
        // the output value in %rax, matching the standard store convention.
        if let (Some(reg), Some(node)) = (out_reg, out_node) {
            self.gen_addr(node)?;
            self.push();
            self.emit(format_args!("  mov {}, %rax", reg));
            self.pop("%rdi");
            self.store(&node.ty)?;
        }
        Ok(())
    }

    fn gen_stmt(&mut self, s: &Stmt) -> Result<(), String> {
        // Long double temporaries never outlive the statement that produced
        // them, so the slot area is recycled here.
        self.ld_next = 0;
        self.gen_stmt_inner(s)
    }

    fn gen_stmt_inner(&mut self, s: &Stmt) -> Result<(), String> {
        match s {
            Stmt::Label(name) => {
                let l = format!(".L.u.{}.{}", self.ret_label, name);
                self.emit(format_args!("{}:", l));
            }
            Stmt::Goto(name) => {
                let l = format!(".L.u.{}.{}", self.ret_label, name);
                self.emit(format_args!("  jmp {}", l));
            }
            Stmt::Null => {}
            Stmt::Asm(a) => {
                if a.unsupported {
                    if a.is_goto {
                        eprintln!("warning: inline asm goto is unsupported (labels are not bound)");
                    } else if a.alt {
                        eprintln!("warning: inline asm alternative-patch template is not bound; fallback calls the runtime __sw_hweight32/64 helpers");
                    } else {
                        eprintln!("warning: inline asm is parsed but no instructions are emitted (unsupported)");
                    }
                    return Ok(());
                }
                self.gen_asm(a)?;
            }
            Stmt::Expr(e) => {
                self.gen_expr(e)?;
            }
            Stmt::Return(v) => {
                if let Some(e) = v {
                    self.gen_expr(e)?;
                    let rt = self.cur_ret.clone();
                    if rt.is_byref() {
                        // Copy the value into the caller supplied destination
                        // and hand that address back in rax
                        let size = size_of(&rt);
                        let slot = self.cur_ret_slot;
                        self.emit(format_args!("  mov {}(%rbp), %rdi", slot));
                        self.w("  mov %rax, %rsi");
                        self.emit(format_args!("  mov ${}, %rcx", size));
                        self.w("  rep movsb");
                        self.emit(format_args!("  mov {}(%rbp), %rax", slot));
                    } else if rt.is_float() != e.ty.is_float()
                        || rt.is_long_double()
                        || e.ty.is_long_double()
                    {
                        self.cast_to(&rt, &e.ty)?;
                    } else if let Some(bw) = rt.bitint_width() {
                        // Returning into `_BitInt(N)` wraps the value to N bits.
                        self.trunc_bitint(bw, !rt.is_unsigned());
                    }
                }
                let l = self.ret_label.clone();
                self.emit(format_args!("  jmp {}", l));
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
                self.w("  cmp $0, %rax");
                self.emit(format_args!("  je .L.else.{}", l_else));
                self.gen_stmt(t)?;
                self.emit(format_args!("  jmp .L.end.{}", l_end));
                self.emit(format_args!(".L.else.{}:", l_else));
                if let Some(e) = e {
                    self.gen_stmt(e)?;
                }
                self.emit(format_args!(".L.end.{}:", l_end));
            }
            Stmt::While { c, body } => {
                let l_begin = self.new_label();
                let l_end = self.new_label();
                let bs = format!(".L.begin.{}", l_begin);
                let es = format!(".L.end.{}", l_end);
                self.emit(format_args!("{}:", bs));
                self.gen_cond(c)?;
                self.w("  cmp $0, %rax");
                self.emit(format_args!("  je {}", es));
                self.brk.push(es.clone());
                self.cont.push(bs.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.cont.pop();
                self.emit(format_args!("  jmp {}", bs));
                self.emit(format_args!("{}:", es));
            }
            Stmt::DoWhile { body, c } => {
                let l_begin = self.new_label();
                let l_cont = self.new_label();
                let l_end = self.new_label();
                let bs = format!(".L.begin.{}", l_begin);
                let cs = format!(".L.cont.{}", l_cont);
                let es = format!(".L.end.{}", l_end);
                self.emit(format_args!("{}:", bs));
                self.brk.push(es.clone());
                self.cont.push(cs.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.cont.pop();
                self.emit(format_args!("{}:", cs));
                self.gen_cond(c)?;
                self.w("  cmp $0, %rax");
                self.emit(format_args!("  jne {}", bs));
                self.emit(format_args!("{}:", es));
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
                self.emit(format_args!("{}:", bs));
                if let Some(c) = cond {
                    self.gen_cond(c)?;
                    self.w("  cmp $0, %rax");
                    self.emit(format_args!("  je {}", es));
                }
                self.brk.push(es.clone());
                self.cont.push(cs.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.cont.pop();
                self.emit(format_args!("{}:", cs));
                if let Some(i) = inc {
                    self.gen_expr(i)?;
                }
                self.emit(format_args!("  jmp {}", bs));
                self.emit(format_args!("{}:", es));
            }
            Stmt::Break => {
                let l = self
                    .brk
                    .last()
                    .cloned()
                    .ok_or_else(|| "'break' outside loop or switch".to_string())?;
                self.emit(format_args!("  jmp {}", l));
            }
            Stmt::Continue => {
                let l = self
                    .cont
                    .last()
                    .cloned()
                    .ok_or_else(|| "'continue' outside loop".to_string())?;
                self.emit(format_args!("  jmp {}", l));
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
                    self.emit(format_args!("  movabs ${}, %rcx", val));
                    self.w("  cmp %rcx, %rax");
                    self.emit(format_args!("  je .L.case.{}", id));
                }
                match default {
                    Some(id) => self.emit(format_args!("  jmp .L.case.{}", id)),
                    None => self.emit(format_args!("  jmp {}", es)),
                }
                self.brk.push(es.clone());
                self.gen_stmt(body)?;
                self.brk.pop();
                self.emit(format_args!("{}:", es));
            }
            Stmt::Case(id) => {
                self.emit(format_args!(".L.case.{}:", id));
            }
        }
        Ok(())
    }
}
