// Syntax analysis: Token sequence -> AST (with type inference and scope management)

use crate::ast::*;
use crate::lexer::{TokKind, Token};
use crate::types::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Default, Clone)]
struct DeclAttr {
    is_typedef: bool,
    is_static: bool,
    is_inline: bool,
    is_extern: bool,
    is_auto: bool,
    is_constexpr: bool,
    is_tls: bool,
    deprecated: bool,
    noreturn: bool,
    maybe_unused: bool,
    nodiscard: bool,
    packed: bool,
    align: Option<usize>,
}

/// Collected layout attributes from one or more `__attribute__((...))` lists.
/// `packed` forces 1-byte member alignment and removes tail padding;
/// `align` is the explicit minimum alignment requested (largest seen).
#[derive(Default, Clone, Copy)]
struct AttrInfo {
    packed: bool,
    align: Option<usize>,
}

impl AttrInfo {
    fn merge(&mut self, other: AttrInfo) {
        if other.packed {
            self.packed = true;
        }
        self.align = match (self.align, other.align) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
    }
}

struct SwitchCtx {
    cases: Vec<(i64, usize)>,
    default: Option<usize>,
}

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
    pub program: Program,
    global_map: HashMap<String, Ty>,
    typedefs: HashMap<String, Ty>,
    tags: HashMap<String, Ty>,
    enum_consts: HashMap<String, i64>,
    constexpr_map: HashMap<String, i64>,
    deprecated_names: HashMap<String, String>,
    noreturn_names: Vec<String>,
    nodiscard_names: Vec<String>,
    warn_unused_var: bool,
    warn_return_type: bool,
    warn_format: bool,
    warn_trunc: bool,
    locals_decl: Vec<String>,
    locals_used: Vec<String>,
    cur_saw_return: bool,
    warned_long_double: bool,
    /// Built-in runtime sources are compiled with pointer-sized `long` even on
    /// LLP64 targets; only user translation units follow the target's `long`.
    runtime_lp64: bool,
    scopes: Vec<HashMap<String, (i64, Ty)>>,
    /// block-scope `static` variables: source name -> private symbol
    static_scopes: Vec<HashMap<String, (String, Ty)>>,
    static_count: usize,
    cur_func: String,
    /// array size expression of a VLA, carried from type_suffix to declaration()
    pending_vla: Option<Node>,
    stack_size: i64,
    locals_max: i64,
    str_count: usize,
    label_count: usize,
    switch_stack: Vec<SwitchCtx>,
    cur_ret: Ty,
    abi: Abi,
    /// C23 keyword mode: `bool` / `true` / `false` / `nullptr` are keywords.
    std_c23: bool,
    /// `#pragma pack(n)` currently in force: member alignment is capped at n.
    pack: Option<usize>,
    /// Saved states for `#pragma pack(push, n)` / `#pragma pack(pop)`.
    pack_stack: Vec<Option<usize>>,
}

fn fold(op: BinOp, a: i64, b: i64) -> Option<i64> {
    Some(match op {
        BinOp::Add => a.wrapping_add(b),
        BinOp::Sub => a.wrapping_sub(b),
        BinOp::Mul => a.wrapping_mul(b),
        BinOp::Div => {
            if b == 0 {
                return None;
            }
            a.wrapping_div(b)
        }
        BinOp::Mod => {
            if b == 0 {
                return None;
            }
            a.wrapping_rem(b)
        }
        BinOp::Eq => (a == b) as i64,
        BinOp::Ne => (a != b) as i64,
        BinOp::Lt => (a < b) as i64,
        BinOp::Le => (a <= b) as i64,
        BinOp::BitAnd => a & b,
        BinOp::BitOr => a | b,
        BinOp::BitXor => a ^ b,
        BinOp::Shl => a.wrapping_shl(b as u32),
        BinOp::Shr => a.wrapping_shr(b as u32),
    })
}

fn const_eval(n: &Node) -> Option<i64> {
    match &n.kind {
        NodeKind::Num(v) => Some(*v),
        NodeKind::Cast(e) => const_eval(e),
        NodeKind::Un { op, e } => {
            let v = const_eval(e)?;
            Some(match op {
                UnOp::Neg => v.wrapping_neg(),
                UnOp::Not => (v == 0) as i64,
                UnOp::BitNot => !v,
            })
        }
        NodeKind::Bin { op, lhs, rhs } => {
            let a = const_eval(lhs)?;
            let b = const_eval(rhs)?;
            fold(*op, a, b)
        }
        // A conditional operator is a constant expression as soon as both arms
        // are, which is how glibc builds the _IS* masks in <ctype.h>. Only the
        // taken arm is evaluated, so the other one may not fold at all.
        NodeKind::Cond { c, a, b } => {
            if const_eval(c)? != 0 {
                const_eval(a)
            } else {
                const_eval(b)
            }
        }
        _ => None,
    }
}

/// Count printf-style conversion specifiers in a format string (`%%` skipped).
fn count_format_args(fmt: &[u8]) -> usize {
    let mut n = 0usize;
    let mut i = 0usize;
    while i < fmt.len() {
        if fmt[i] == b'%' {
            if i + 1 < fmt.len() && fmt[i + 1] == b'%' {
                i += 2;
                continue;
            }
            n += 1;
        }
        i += 1;
    }
    n
}

/// Compile-time fold for a 128-bit constant, returning (high64, low64) as two
/// two's-complement halves. Used only for global __int128 initializers.
fn const_eval128(n: &Node) -> Option<(u64, u64)> {
    match &n.kind {
        NodeKind::Num(v) => Some((0, *v as u64)),
        NodeKind::Cast(e) => {
            let (mut h, l) = const_eval128(e)?;
            if n.ty == Ty::Int128 && (l >> 63) == 1 {
                h = !0u64;
            }
            Some((h, l))
        }
        NodeKind::Un { op, e } => {
            let (h, l) = const_eval128(e)?;
            Some(match op {
                UnOp::Neg => {
                    let lo = l.wrapping_neg();
                    let hi = h.wrapping_neg().wrapping_sub((lo != 0) as u64);
                    (hi, lo)
                }
                UnOp::Not => ((h == 0 && l == 0) as u64, 0),
                UnOp::BitNot => (!h, !l),
            })
        }
        NodeKind::Bin { op, lhs, rhs } => {
            let (ah, al) = const_eval128(lhs)?;
            let (bh, bl) = const_eval128(rhs)?;
            Some(match op {
                BinOp::Add => {
                    let lo = al.wrapping_add(bl);
                    let carry = (lo < al) as u64;
                    (ah.wrapping_add(bh).wrapping_add(carry), lo)
                }
                BinOp::Sub => {
                    let lo = al.wrapping_sub(bl);
                    let borrow = (lo > al) as u64;
                    (ah.wrapping_sub(bh).wrapping_sub(borrow), lo)
                }
                BinOp::Mul => {
                    let p0 = (al as u128) * (bl as u128);
                    let cross = (ah as u128) * (bl as u128) + (al as u128) * (bh as u128);
                    let full = p0 + (cross << 64);
                    ((full >> 64) as u64, full as u64)
                }
                BinOp::BitAnd => (ah & bh, al & bl),
                BinOp::BitOr => (ah | bh, al | bl),
                BinOp::BitXor => (ah ^ bh, al ^ bl),
                BinOp::Shl => {
                    let b = bl as u32;
                    if b >= 128 {
                        (0, 0)
                    } else if b >= 64 {
                        ((al << (b - 64)), 0)
                    } else {
                        let lo = al << b;
                        let hi = (ah << b) | (al >> (64 - b));
                        (hi, lo)
                    }
                }
                BinOp::Shr => {
                    let b = bl as u32;
                    if b >= 128 {
                        (0, 0)
                    } else if b >= 64 {
                        (0, al >> (b - 64))
                    } else {
                        let hi = ah >> b;
                        let lo = (al >> b) | (ah << (64 - b));
                        (hi, lo)
                    }
                }
                _ => return None,
            })
        }
        _ => None,
    }
}

fn stdio_header(name: &str) -> Option<&'static str> {    match name {
        "printf" | "sprintf" | "snprintf" | "puts" | "putchar" | "getchar"
        | "scanf" | "sscanf" | "fscanf" | "fopen" | "fclose" | "fread" | "fwrite"
        | "feof" | "fflush" | "remove" | "rename" | "perror"
        | "fgetc" | "fputc" | "fgets" | "fputs" => Some("stdio.h"),
        "malloc" | "free" | "realloc" | "calloc" | "exit" | "atoi" | "atof" | "abort"
        | "atol" | "strtol" | "rand" | "srand" => {
            Some("stdlib.h")
        }
        "strlen" | "strcpy" | "strncpy" | "strcmp" | "strncmp" | "strcat" | "memcpy"
        | "memset" => Some("string.h"),
        _ => None,
    }
}

impl Parser {
    /// Compile the built-in runtime (libc) with pointer-sized `long` even on
    /// LLP64 targets. The runtime is internal and written against `long` being
    /// pointer-sized; only user translation units follow the target ABI.
    pub fn runtime_lp64(mut self) -> Self {
        self.runtime_lp64 = true;
        self
    }

    pub fn new(toks: Vec<Token>, abi: Abi, std_c23: bool) -> Self {
        Parser {
            toks,
            pos: 0,
            program: Program::default(),
            global_map: HashMap::new(),
            typedefs: HashMap::new(),
            tags: HashMap::new(),
            enum_consts: HashMap::new(),
            constexpr_map: HashMap::new(),
            deprecated_names: HashMap::new(),
            noreturn_names: Vec::new(),
            nodiscard_names: Vec::new(),
            warn_unused_var: false,
            warn_return_type: false,
            warn_format: false,
            warn_trunc: false,
            locals_decl: Vec::new(),
            locals_used: Vec::new(),
            cur_saw_return: false,
            warned_long_double: false,
            runtime_lp64: false,
            scopes: Vec::new(),
            static_scopes: Vec::new(),
            static_count: 0,
            cur_func: String::new(),
            pending_vla: None,
            stack_size: 0,
            locals_max: 0,
            str_count: 0,
            label_count: 0,
            switch_stack: Vec::new(),
            cur_ret: Ty::Int,
            abi,
            std_c23,
            pack: None,
            pack_stack: Vec::new(),
        }
    }

    /// Enable specific `-Wall`-style diagnostics before parsing.
    pub fn warn_flags(mut self, unused_var: bool, return_type: bool, format: bool, trunc: bool) -> Self {
        self.warn_unused_var = unused_var;
        self.warn_return_type = return_type;
        self.warn_format = format;
        self.warn_trunc = trunc;
        self
    }

    /// Consume any `#pragma pack` markers the preprocessor left in the stream and
    /// update the alignment state. Accepted forms: `pack()`, `pack(n)`,
    /// `pack(push)`, `pack(push, n)`, `pack(pop)` and `pack(pop, n)`.
    fn absorb_pragma_pack(&mut self) {
        while self.peek().text == "__rcc_pragma_pack" {
            self.next();
            let mut args: Vec<String> = Vec::new();
            if self.consume("(") {
                while !self.at(")") && !self.at_eof() {
                    let t = self.next();
                    args.push(if t.text.is_empty() && t.kind == TokKind::Num {
                        t.val.to_string()
                    } else {
                        t.text
                    });
                }
                self.consume(")");
            }
            // The marker carries only what followed the pragma name, so the
            // argument list is already clean apart from separators.
            let rest: Vec<&str> = args
                .iter()
                .map(|s| s.as_str())
                .filter(|s| *s != "(" && *s != ")" && *s != ",")
                .collect();            let num: Option<usize> = rest
                .iter()
                .find_map(|a| a.parse::<i64>().ok())
                .and_then(|n| if n > 0 { Some(n as usize) } else { None });
            match rest.first().copied() {
                Some("push") => {
                    self.pack_stack.push(self.pack);
                    if let Some(n) = num {
                        self.pack = Some(n);
                    }
                }
                Some("pop") => {
                    self.pack = self.pack_stack.pop().unwrap_or(None);
                    if let Some(n) = num {
                        self.pack = Some(n);
                    }
                }
                _ => self.pack = num,
            }
        }
    }

    fn note_local_decl(&mut self, name: &str) {        self.locals_decl.push(name.to_string());
    }

    fn mark_local_used(&mut self, name: &str) {
        if !self.locals_used.iter().any(|s| s == name) {
            self.locals_used.push(name.to_string());
        }
    }

    fn str_bytes(&self, n: &Node) -> Option<Vec<u8>> {
        match &n.kind {
            NodeKind::Str(label) => self
                .program
                .strings
                .iter()
                .find(|(l, _)| l == label)
                .map(|(_, b)| b.clone()),
            _ => None,
        }
    }

    // ---------- token utilities ----------

    fn peek(&self) -> &Token {
        &self.toks[self.pos]
    }
    fn peek_at(&self, n: usize) -> &Token {
        self.toks
            .get(self.pos + n)
            .unwrap_or_else(|| self.toks.last().unwrap())
    }
    fn at(&self, s: &str) -> bool {
        self.peek().text == s
    }
    fn at_eof(&self) -> bool {
        self.peek().kind == TokKind::Eof
    }
    fn next(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }
    fn consume(&mut self, s: &str) -> bool {
        if self.at(s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> Result<(), String> {
        if self.consume(s) {
            Ok(())
        } else {
            Err(self.err(&format!("expected '{}' but found '{}'", s, self.peek().text)))
        }
    }
    fn err(&self, msg: &str) -> String {
        format!("line {}: {}", self.peek().line, msg)
    }

    /// Dry-run count of the top-level elements in a brace-list initializer that
    /// starts at token index `start` (which must be `{`). The token stream is
    /// scanned but not consumed, so the regular initializer parser can re-read it.
    fn count_brace_list_at(&self, start: usize) -> Result<usize, String> {
        let mut i = start;
        if i >= self.toks.len() || self.toks[i].text != "{" {
            return Err(self.err("array initializer must be a brace list or a string"));
        }
        i += 1;
        let mut depth = 1usize;
        let mut paren = 0usize;
        let mut commas = 0usize;
        let mut nonempty = false;
        while depth > 0 && i < self.toks.len() {
            let t = &self.toks[i];
            match t.text.as_str() {
                "{" => depth += 1,
                "}" => depth -= 1,
                "(" => paren += 1,
                ")" => paren -= 1,
                "," => {
                    if depth == 1 && paren == 0 {
                        commas += 1;
                    }
                }
                _ => {
                    nonempty = true;
                }
            }
            i += 1;
        }
        if depth != 0 {
            return Err(self.err("unterminated array initializer"));
        }
        Ok(if nonempty { commas + 1 } else { 0 })
    }

    /// Deduce the element count for an incomplete array (`T arr[] = ...`) whose
    /// initializer follows `=`. Handles both string literals and brace lists.
    fn deduce_incomplete_array(&self) -> Option<usize> {
        if !self.at("=") {
            return None;
        }
        let nxt = self.peek_at(1);
        if nxt.kind == TokKind::Str {
            return Some(nxt.bytes.len() + 1);
        }
        if nxt.text == "{" {
            return self.count_brace_list_at(self.pos + 1).ok();
        }
        None
    }

    fn skip_designator(&mut self) {
        if self.at(".") {
            self.next();
            if self.peek().is_ident() {
                self.next();
            }
            if self.at("=") {
                self.next();
            }
        } else if self.at("[") {
            self.next();
            let _ = self.expr();
            self.expect("]").ok();
            if self.at("=") {
                self.next();
            }
        }
    }

    fn skip_paren_group(&mut self) {
        if self.at("(") {
            self.next();
            let mut depth = 1;
            while depth > 0 && !self.at_eof() {
                if self.at("(") {
                    depth += 1;
                } else if self.at(")") {
                    depth -= 1;
                }
                self.next();
            }
        }
    }

    fn skip_trailing_attrs(&mut self) {
        loop {
            if self.at("__attribute__") {
                self.skip_attribute();
                continue;
            }
            if self.at("[") && self.peek_at(1).is("[") {
                let _ = self.parse_std_attr_list();
                continue;
            }
            if self.peek().is_ident() && is_annotation_macro(&self.peek().text) {
                self.next();
                self.skip_paren_group();
                continue;
            }
            break;
        }
    }

    fn skip_attribute(&mut self) {
        // __attribute__((...)) is ignored entirely
        if self.at("__attribute__") {
            self.next();
            if self.consume("(") {
                let mut depth = 1;
                while depth > 0 && !self.at_eof() {
                    if self.at("(") {
                        depth += 1;
                    } else if self.at(")") {
                        depth -= 1;
                    }
                    self.next();
                }
            }
        }
    }

    /// Consume any leading `__attribute__((...))` lists and extract the layout
    /// directives (`packed`, `aligned(N)` / `__packed__`, `__aligned__`).
    /// Unknown attributes are skipped without affecting the layout.
    fn parse_attrs(&mut self) -> AttrInfo {
        let mut info = AttrInfo::default();
        while self.at("__attribute__") {
            self.next();
            if !self.consume("(") {
                continue;
            }
            let mut depth = 1usize;
            while depth > 0 && !self.at_eof() {
                match self.peek().text.as_str() {
                    "packed" | "__packed__" => {
                        info.packed = true;
                        self.next();
                    }
                    "aligned" | "__aligned__" => {
                        self.next();
                        if self.consume("(") {
                            depth += 1;
                            if self.peek().kind == TokKind::Num {
                                let v = self.next().val.max(0) as usize;
                                info.align = Some(info.align.map(|a| a.max(v)).unwrap_or(v));
                            }
                        }
                    }
                    "(" => {
                        depth += 1;
                        self.next();
                    }
                    ")" => {
                        depth -= 1;
                        self.next();
                    }
                    _ => {
                        self.next();
                    }
                }
            }
        }
        info
    }

    /// Consume C23 standard attribute lists `[[a, b("msg"), ...]]` and return
    /// the attribute names (arguments are skipped). Called in declaration and
    /// statement positions.
    fn parse_std_attr_list(&mut self) -> Vec<String> {
        let mut names = Vec::new();
        while self.at("[") && self.peek_at(1).is("[") {
            self.next();
            self.next();
            loop {
                if self.consume("]") {
                    self.consume("]");
                    break;
                }
                if self.peek().is_ident() {
                    names.push(self.next().text);
                    if self.consume("(") {
                        let mut depth = 1usize;
                        while depth > 0 && !self.at_eof() {
                            if self.at("(") {
                                depth += 1;
                            } else if self.at(")") {
                                depth -= 1;
                            }
                            self.next();
                        }
                    }
                } else if self.consume(",") {
                    // next attribute
                } else {
                    self.next();
                }
            }
        }
        names
    }

    // ---------- scopes ----------

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
        self.static_scopes.push(HashMap::new());
    }
    fn pop_scope(&mut self) {
        self.scopes.pop();
        self.static_scopes.pop();
    }
    fn declare_static(&mut self, name: &str, sym: String, ty: Ty) {
        if let Some(s) = self.static_scopes.last_mut() {
            s.insert(name.to_string(), (sym, ty));
        }
    }
    fn lookup_static(&self, name: &str) -> Option<(String, Ty)> {
        for s in self.static_scopes.iter().rev() {
            if let Some(v) = s.get(name) {
                return Some(v.clone());
            }
        }
        None
    }
    fn declare_local(&mut self, name: &str, off: i64, ty: Ty) -> Result<(), String> {
        let scope = self.scopes.last_mut().unwrap();
        if scope.contains_key(name) {
            return Err(self.err(&format!("redefinition of '{}'", name)));
        }
        scope.insert(name.to_string(), (off, ty));
        Ok(())
    }
    fn lookup_local(&self, name: &str) -> Option<(i64, Ty)> {
        for s in self.scopes.iter().rev() {
            if let Some(v) = s.get(name) {
                return Some(v.clone());
            }
        }
        None
    }
    fn new_local(&mut self, ty: &Ty) -> i64 {
        let size = size_of(ty).max(1) as usize;
        let align = align_of(ty).max(1) as usize;
        self.new_local_bytes(size, align)
    }

    fn new_local_bytes(&mut self, size: usize, align: usize) -> i64 {
        self.stack_size = align_to(self.stack_size as usize + size, align) as i64;
        let off = -self.stack_size;
        if self.stack_size > self.locals_max {
            self.locals_max = self.stack_size;
        }
        off
    }

    fn new_label(&mut self) -> usize {
        self.label_count += 1;
        self.label_count
    }

    /// Flag the argument mismatch that silently corrupts memory: a pointer
    /// whose pointee width differs from the parameter's, for example `long *`
    /// passed where a 64-bit `time_t *` is declared on Windows.
    fn check_call_args(&mut self, name: &str, f: &FuncTy, args: &[Node]) -> Result<(), String> {
        let mut i = 0;
        while i < args.len() && i < f.params.len() {
            let want = f.params[i].decay();
            let got = args[i].ty.decay();
            if let (Ty::Ptr(a), Ty::Ptr(b)) = (&want, &got) {
                if !matches!(**a, Ty::Void)
                    && !matches!(**b, Ty::Void)
                    && size_of(a) != size_of(b)
                {
                    let who = if name.is_empty() {
                        format!("argument {}", i + 1)
                    } else {
                        format!("argument {} of '{}'", i + 1, name)
                    };
                    return Err(self.err(&format!(
                        "incompatible pointer types: {} is '{}', but '{}' is expected",
                        who,
                        got.describe(),
                        want.describe()
                    )));
                }
            }
            i = i + 1;
        }
        Ok(())
    }

    fn intern_string(&mut self, bytes: Vec<u8>) -> String {
        let label = format!(".L.str.{}", self.str_count);
        self.str_count += 1;
        let mut data = bytes;
        data.push(0);
        self.program.strings.push((label.clone(), data));
        label
    }

    // ---------- type-name determination ----------

    fn is_typename_at(&self, idx: usize) -> bool {
        let t = match self.toks.get(idx) {
            Some(t) => t,
            None => return false,
        };
        if t.kind != TokKind::Ident {
            return false;
        }
        if self.std_c23 && (t.text == "bool" || t.text == "nullptr_t" || t.text == "constexpr") {
            return true;
        }
        match t.text.as_str() {
            "void" | "char" | "short" | "int" | "long" | "float" | "double" | "signed"
            | "unsigned" | "struct" | "union" | "enum" | "const" | "volatile" | "static"
            | "extern" | "typedef" | "inline" | "register" | "auto" | "restrict" | "_Bool"
            | "_Noreturn" | "typeof" | "__typeof__" | "typeof_unqual" | "__signed__"
            | "_BitInt" | "_Thread_local" | "__thread"
            | "__inline__" | "__inline" | "__const__" | "__volatile__" | "__restrict__"
            | "__extension__" | "__int128" | "__int128_t" | "__uint128_t"
            | "_Float16" | "_Float128"
            | "_Decimal32" | "_Decimal64" | "_Decimal128" => true,
            other => self.typedefs.contains_key(other),
        }
    }

    // ---------- declaration specifiers ----------

    fn declspec(&mut self, attr: &mut DeclAttr) -> Result<Ty, String> {
        let mut base: Option<Ty> = None;
        let mut n_long = 0;
        let mut is_short = false;
        let mut is_unsigned = false;
        let mut any = false;
        // A tagged definition ends the declaration unless a qualifier follows;
        // `struct S { int x; } int y;` must be rejected, not read as `struct S`
        // returning function followed by a stray block
        let mut tag_defined = false;

        loop {
            if self.peek().kind != TokKind::Ident {
                break;
            }
            let text = self.peek().text.clone();
            if tag_defined && is_decl_keyword(&text) && !is_qualifier_keyword(&text) {
                return Err(self.err("expected ';' but found a type name"));
            }
            match text.as_str() {
                "typedef" => {
                    attr.is_typedef = true;
                    self.next();
                }
                "inline" | "__inline" | "__inline__" | "__forceinline" => {
                    attr.is_inline = true;
                    self.next();
                }
                "static" => {
                    attr.is_static = true;
                    self.next();
                }
                "extern" => {
                    attr.is_extern = true;
                    self.next();
                }
                "unsigned" => {
                    is_unsigned = true;
                    self.next();
                }
                "auto" if self.std_c23 => {
                    attr.is_auto = true;
                    self.next();
                }
                "constexpr" if self.std_c23 => {
                    attr.is_constexpr = true;
                    self.next();
                }
                "const" | "volatile" | "register" | "auto" | "inline" | "restrict"
                | "_Noreturn" | "signed" | "__signed__" | "__inline__" | "__inline"
                | "__const__" | "__volatile__" | "__restrict__" | "__extension__" => {
                    self.next();
                }
                // Kernel annotation modifiers: ignored at any position within a typedef/declaration specifier; they do not affect type parsing.
                "__bitwise" | "__bitwise__" | "__force" | "__user" | "__iomem" | "__kernel"
                | "__nocast" | "__private" | "__acquire" | "__release" | "__safe"
                | "__must_check" | "__init" | "__exit" | "__read_mostly" | "__percpu"
                | "__rcu" | "__pmem" => {
                    self.next();
                }
                "long" => {
                    n_long += 1;
                    self.next();
                }
                "short" => {
                    is_short = true;
                    self.next();
                }
                "int" => {
                    self.next();
                }
                "__int128" | "__int128_t" => {
                    base = Some(Ty::Int128);
                    self.next();
                }
                "__uint128_t" => {
                    base = Some(Ty::Unsigned128);
                    self.next();
                }
                "_BitInt" => {
                    self.next();
                    self.expect("(")?;
                    let e = self.assign_expr()?;
                    self.expect(")")?;
                    let n = const_eval(&e).ok_or_else(|| {
                        self.err("_BitInt width must be an integer constant expression")
                    })?;
                    if n < 1 || n > 128 {
                        return Err(self.err("_BitInt width must be between 1 and 128"));
                    }
                    if n > 64 {
                        // Rejected rather than mis-compiled: the x86-64 backend
                        // carries a single 64-bit limb, so a wider value would
                        // silently wrap at the wrong boundary.
                        return Err(self.err(
                            "unsupported type: _BitInt(N) with N > 64 is not implemented in this build",
                        ));
                    }
                    base = Some(Ty::BitInt(n as u32));
                }
                "_Thread_local" | "__thread" => {
                    // Real thread-local storage: the object lives in its own
                    // TLS block, one copy per thread, reached through %fs.
                    attr.is_tls = true;
                    self.next();
                }
                "char" => {
                    base = Some(Ty::Char);
                    self.next();
                }
                "_Bool" => {
                    base = Some(Ty::Char);
                    self.next();
                }
                "bool" if self.std_c23 => {
                    base = Some(Ty::Char);
                    self.next();
                }
                "nullptr_t" if self.std_c23 => {
                    base = Some(Ty::Ptr(Box::new(Ty::Void)));
                    self.next();
                }
                "void" => {
                    base = Some(Ty::Void);
                    self.next();
                }
                // glibc typedefs these to float/double/long double in
                // <bits/floatn-common.h> when the compiler does not provide
                // them natively, so they resolve as ordinary typedef names.
                // _Float16 (binary16) and _Float128 (binary128) have no
                // representation here, and _Decimal* is not implemented.
                "_Float16" | "_Float128" | "_Decimal32" | "_Decimal64" | "_Decimal128" => {
                    return Err(self.err(&format!(
                        "unsupported type: '{}' is not implemented in this build",
                        text
                    )));
                }
                "float" | "double" => {
                    base = Some(Ty::Double);
                    self.next();
                }
                "struct" | "union" => {
                    let is_union = text == "union";
                    self.next();
                    let defines = self.at("{") || (self.peek().is_ident() && self.peek_at(1).text == "{");
                    base = Some(self.struct_decl(is_union, attr)?);
                    if defines {
                        tag_defined = true;
                    }
                }
                "enum" => {
                    self.next();
                    let defines = self.at("{") || (self.peek().is_ident() && self.peek_at(1).text == "{");
                    base = Some(self.enum_decl()?);
                    if defines {
                        tag_defined = true;
                    }
                }
                "typeof" | "__typeof__" | "typeof_unqual" => {
                    self.next();
                    base = Some(self.parse_typeof_operand()?);
                    any = true;
                }
                "__attribute__" => {
                    let a = self.parse_attrs();
                    attr.packed |= a.packed;
                    attr.align = match (attr.align, a.align) {
                        (Some(x), Some(y)) => Some(x.max(y)),
                        (Some(x), None) => Some(x),
                        (None, Some(y)) => Some(y),
                        (None, None) => None,
                    };
                    continue;
                }
                _ => {
                    // Kernel annotation macros: `__printf(1,2)` / `__nonnull(...)` and the like appear as NAME(...);
                    // skip the whole parenthesized group attribute-style, without entering type-specifier parsing.
                    if is_annotation_macro(&text) {
                        self.next();
                        self.skip_paren_group();
                        continue;
                    }
                    if base.is_none() && n_long == 0 && !is_short {
                        if let Some(t) = self.typedefs.get(&text).cloned() {
                            base = Some(t);
                            self.next();
                            any = true;
                            continue;
                        }
                    }
                    break;
                }
            }
            any = true;
        }

        if !any {
            return Err(self.err("expected a type specifier"));
        }

        if n_long >= 1 && matches!(base, Some(Ty::Double)) {
            // A true 80-bit x87 value exists only for x86-64 System V, which is
            // the ABI the x64 backend implements. Elsewhere `long double`
            // collapses to `double`, which the ABI defines as correct on Win64
            // and i386 and keeps the aarch64/armv7 ports building.
            if matches!(self.abi, Abi::SysV) {
                base = Some(Ty::LongDouble);
            } else if matches!(self.abi, Abi::Win64 | Abi::Win32) {
                // MSVC's long double *is* double: nothing is lost, so a warning
                // here would only be noise on a correct program.
            } else if !self.warned_long_double {
                self.warned_long_double = true;
                self.program.warnings.push(
                    "long double is treated as double on this target; 80-bit x87 is x86-64 System V only"
                        .to_string(),
                );
            }
        }

        let ty = if let Some(b) = base {
            match b {
                // LLP64 (Windows): `long` is 32 bits and `long long` is 64 bits;
                // everywhere else both are pointer-sized. `long` therefore maps to
                // Ty::Int on Windows so sizeof/alignof/layout follow MSVC.
                Ty::Int if n_long >= 2 => Ty::Long,
                Ty::Int if n_long == 1 => {
                    if matches!(self.abi, Abi::Win64 | Abi::Win32) && !self.runtime_lp64 {
                        Ty::Int
                    } else {
                        Ty::Long
                    }
                }
                other => other,
            }
        } else if n_long >= 2 {
            Ty::Long
        } else if n_long == 1 {
            if matches!(self.abi, Abi::Win64 | Abi::Win32) && !self.runtime_lp64 {
                Ty::Int
            } else {
                Ty::Long
            }
        } else if is_short {
            Ty::Short
        } else {
            Ty::Int
        };
        // unsigned only matters for integers: wrap it without changing the width
        if is_unsigned && ty.is_integer() && !ty.is_unsigned() {
            if ty == Ty::Int128 {
                return Ok(Ty::Unsigned128);
            }
            return Ok(Ty::Unsigned(Box::new(ty)));
        }
        Ok(ty)
    }

    fn struct_decl(&mut self, is_union: bool, head: &DeclAttr) -> Result<Ty, String> {
        // Layout attributes carried on the type: those written before `struct`,
        // those written between tag and `{}`, and those written after `}`.
        let mut sattr = AttrInfo {
            packed: head.packed,
            align: head.align,
        };
        let mut tag = String::new();
        // Attributes sitting between `struct` and the tag are parsed here.
        let pre = self.parse_attrs();
        sattr.merge(pre);
        if self.peek().is_ident() && !self.at("{") {
            tag = self.next().text;
        }
        let mid = self.parse_attrs();
        sattr.merge(mid);
        let make = |d: Rc<StructDef>| {
            if is_union {
                Ty::Union(d)
            } else {
                Ty::Struct(d)
            }
        };

        if !self.consume("{") {
            if let Some(t) = self.tags.get(&tag) {
                return Ok(t.clone());
            }
            // Forward declaration: an incomplete type (usable only as a pointer)
            let def = Rc::new(StructDef {
                tag: tag.clone(),
                members: RefCell::new(vec![]),
                size: RefCell::new(0),
                align: RefCell::new(1),
                is_union,
                complete: RefCell::new(false),
            });
            let ty = make(def);
            self.tags.insert(tag, ty.clone());
            return Ok(ty);
        }

        let mut members: Vec<Member> = Vec::new();
        let mut offset = 0usize;
        let mut max_align = 1usize;
        let mut max_size = 0usize;

        while !self.consume("}") {
            self.absorb_pragma_pack();
            if self.consume("}") {
                break;
            }
            let mut attr = DeclAttr::default();
            let base = self.declspec(&mut attr)?;
            loop {
                let (name, ty) = self.declarator(base.clone())?;
                let mattr = self.parse_attrs();
                if self.consume(":") {
                    // Bit-fields: handled as ordinary members (no packing)
                    let _ = self.const_expr()?;
                }
                // Member alignment: packed struct forces 1; an explicit member
                // aligned(N) wins over the natural alignment.
                let natural_al = align_of(&ty);
                let mut m_al = mattr.align.unwrap_or(natural_al);
                if sattr.packed {
                    m_al = 1;
                } else if let Some(p) = self.pack {
                    // `#pragma pack(n)` caps the alignment of every member,
                    // including members whose type is aligned more strictly.
                    if m_al > p {
                        m_al = p;
                    }
                }
                let sz = size_of(&ty);
                if m_al > max_align {
                    max_align = m_al;
                }
                if is_union {
                    offset = 0;
                    if sz > max_size {
                        max_size = sz;
                    }
                } else {
                    offset = align_to(offset, m_al);
                    if offset + sz > max_size {
                        max_size = offset + sz;
                    }
                }
                if let Some(n) = &name {
                    members.push(Member {
                        name: n.clone(),
                        ty,
                        offset,
                    });
                } else {
                    // Anonymous nested struct/union member: member names are promoted directly to the enclosing scope
                    match &ty {
                        Ty::Struct(inner) | Ty::Union(inner) => {
                            let base_off = if is_union {
                                0
                            } else if sattr.packed {
                                offset
                            } else {
                                align_to(offset, *inner.align.borrow())
                            };
                            for m in inner.members.borrow().iter() {
                                members.push(Member {
                                    name: m.name.clone(),
                                    ty: m.ty.clone(),
                                    offset: base_off + m.offset,
                                });
                            }
                            if inner.align.borrow().clone() > max_align {
                                max_align = *inner.align.borrow();
                            }
                            if is_union {
                                if *inner.size.borrow() > max_size {
                                    max_size = *inner.size.borrow();
                                }
                            } else {
                                offset = base_off + *inner.size.borrow();
                                if offset > max_size {
                                    max_size = offset;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if !is_union && name.is_some() {
                    offset += sz;
                }
                if !self.consume(",") {
                    break;
                }
            }
            self.expect(";")?;
        }

        // Attributes written after the closing `}` still apply to the type.
        sattr.merge(self.parse_attrs());
        let struct_align = if sattr.packed {
            1
        } else if let (Some(p), None) = (self.pack, sattr.align) {
            max_align.min(p)
        } else {
            sattr.align.unwrap_or(max_align).max(max_align)
        };
        let size = if sattr.packed {
            max_size
        } else {
            align_to(max_size, struct_align)
        };
        // Reuse the forward-declared transient Rc when one exists, so any Node /
        // Ty that already captured it observes the completed members in place.
        // Otherwise allocate a fresh canonical Rc.
        let existing = if !tag.is_empty() {
            match self.tags.get(&tag) {
                Some(Ty::Struct(d)) if !is_union => Some(d.clone()),
                Some(Ty::Union(d)) if is_union => Some(d.clone()),
                _ => None,
            }
        } else {
            None
        };
        let def = match existing {
            Some(d) => {
                *d.members.borrow_mut() = members;
                *d.size.borrow_mut() = size;
                *d.align.borrow_mut() = struct_align;
                *d.complete.borrow_mut() = true;
                d
            }
            None => Rc::new(StructDef {
                tag: tag.clone(),
                members: RefCell::new(members),
                size: RefCell::new(size),
                align: RefCell::new(struct_align),
                is_union,
                complete: RefCell::new(true),
            }),
        };
        let ty = make(def);
        if !tag.is_empty() {
            self.tags.insert(tag, ty.clone());
        }
        Ok(ty)
    }

    fn enum_decl(&mut self) -> Result<Ty, String> {
        if self.peek().is_ident() && !self.at("{") {
            self.next();
        }
        if self.consume("{") {
            let mut val: i64 = 0;
            while !self.consume("}") {
                if !self.peek().is_ident() {
                    return Err(self.err("expected enumerator name"));
                }
                let name = self.next().text;
                if self.consume("=") {
                    val = self.const_expr()?;
                }
                self.enum_consts.insert(name, val);
                val += 1;
                if !self.consume(",") {
                    self.expect("}")?;
                    break;
                }
            }
        }
        Ok(Ty::Int)
    }

    fn declarator(&mut self, ty: Ty) -> Result<(Option<String>, Ty), String> {
        let mut ty = ty;
        while self.consume("*") {
            // Skip pointer qualifiers (including GNU synonyms)
            while self.at("const") || self.at("volatile") || self.at("restrict")
                || self.at("__const__") || self.at("__volatile__") || self.at("__restrict__")
                || self.at("__restrict") || self.at("__extension__")
            {
                self.next();
            }
            ty = Ty::Ptr(Box::new(ty));
        }
        self.skip_attribute();

        if self.at("(") {
            // Parenthesized declarator: parse the outer suffix first, then return inside the parentheses and re-parse
            let inner_start = self.pos + 1;
            let mut depth = 0i32;
            let mut j = self.pos;
            while j < self.toks.len() {
                if self.toks[j].is("(") {
                    depth += 1;
                } else if self.toks[j].is(")") {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j += 1;
            }
            if depth != 0 {
                return Err(self.err("unbalanced parentheses in declarator"));
            }
            self.pos = j + 1;
            let outer = self.type_suffix(ty)?;
            // The outer suffix has already been parsed once; record the end position, then jump back after the inner parse finishes
            let outer_end = self.pos;
            self.pos = inner_start;
            let (name, inner_ty) = self.declarator(outer)?;
            self.expect(")")?;
            self.pos = outer_end;
            return Ok((name, inner_ty));
        }

        let name = if self.peek().is_ident() {
            Some(self.next().text)
        } else {
            None
        };
        let ty = self.type_suffix(ty)?;
        Ok((name, ty))
    }

    fn type_suffix(&mut self, ty: Ty) -> Result<Ty, String> {
        if self.consume("(") {
            let (params, names, variadic, void_sig) = self.func_params()?;
            let ret = self.type_suffix(ty)?;
            return Ok(Ty::Func(Rc::new(FuncTy {
                ret,
                params,
                names,
                variadic,
                void_sig,
            })));
        }
        if self.consume("[") {
            let mut n = 0usize;
            let mut runtime: Option<Node> = None;
            if !self.at("]") {
                let save = self.pos;
                match self.const_expr() {
                    Ok(v) => {
                        if v < 0 {
                            return Err(self.err("negative array size"));
                        }
                        n = v as usize;
                    }
                    Err(_) => {
                        // Not a constant: this is a variable length array
                        self.pos = save;
                        let e = self.assign_expr()?;
                        runtime = Some(e);
                        n = 0;
                    }
                }
            }
            self.expect("]")?;
            let inner = self.type_suffix(ty)?;
            if runtime.is_some() {
                self.pending_vla = runtime;
            }
            return Ok(Ty::Array(Box::new(inner), n));
        }
        Ok(ty)
    }

    fn func_params(&mut self) -> Result<(Vec<Ty>, Vec<String>, bool, bool), String> {
        let mut tys = Vec::new();
        let mut names = Vec::new();
        let mut variadic = false;

        if self.consume(")") {
            return Ok((tys, names, false, false));
        }
        if self.at("void") && self.peek_at(1).text == ")" {
            self.next();
            self.next();
            return Ok((tys, names, false, true));
        }
        loop {
            if self.consume("...") {
                variadic = true;
                break;
            }
            let mut attr = DeclAttr::default();
            let base = self.declspec(&mut attr)?;
            let (name, ty) = self.declarator(base)?;
            self.skip_attribute();
            let ty = match &ty {
                Ty::Array(e, _) => Ty::Ptr(e.clone()),
                other => other.clone(),
            };
            tys.push(ty);
            names.push(name.unwrap_or_default());
            if !self.consume(",") {
                break;
            }
        }
        self.expect(")")?;
        Ok((tys, names, variadic, false))
    }

    // ---------- top level ----------

    pub fn parse_program(mut self) -> Result<Program, String> {
        while !self.at_eof() {
            self.absorb_pragma_pack();
            if self.at_eof() {
                break;
            }
            while self.at("__attribute__") {
                self.skip_attribute();
            }
            while self.peek().is_ident() && is_annotation_macro(&self.peek().text) {
                self.next();
                self.skip_paren_group();
            }
            // Tolerate empty top-level declarations (bare semicolons left by empty macro expansion)
            if self.consume(";") {
                continue;
            }
            if self.peek().text == "_Static_assert" || self.peek().text == "static_assert" {
                self.parse_static_assert()?;
                continue;
            }
            let std_attrs = self.parse_std_attr_list();
            let mut attr = DeclAttr::default();
            attr.deprecated = std_attrs.iter().any(|a| a == "deprecated");
            attr.noreturn = std_attrs.iter().any(|a| a == "noreturn");
            attr.nodiscard = std_attrs.iter().any(|a| a == "nodiscard");
            if !self.is_typename_at(self.pos) {
                return Err(self.err(&format!(
                    "expected declaration but found '{}'",
                    self.peek().text
                )));
            }
            let base = self.declspec(&mut attr)?;
            if attr.is_auto {
                return Err(self.err("auto type deduction is only allowed inside functions"));
            }
            if attr.is_constexpr {
                let (name, ty) = self.declarator(base.clone())?;
                let name = match name {
                    Some(n) => n,
                    None => return Err(self.err("constexpr requires a name")),
                };
                if let Ty::Func(f) = ty.clone() {
                    // C23 has no `constexpr` functions (gcc rejects them the same
                    // way); report a matching diagnostic.
                    let _ = f;
                    return Err(self.err(
                        "constexpr requires an initialized data declaration (C23 has no constexpr functions)",
                    ));
                }
                // C23 file-scope constexpr object: constant initializer, usable
                // both in constant contexts (array bounds, case) and at runtime.
                if !self.consume("=") {
                    return Err(self.err("constexpr object requires an initializer"));
                }
                let init = self.assign_expr()?;
                let v = const_eval(&init)
                    .ok_or_else(|| self.err("constexpr initializer must be a constant expression"))?;
                self.constexpr_map.insert(name.clone(), v);
                let sz = size_of(&ty);
                let mut data = vec![0u8; sz];
                for k in 0..sz {
                    data[k] = ((v >> (8 * k)) & 0xff) as u8;
                }
                self.global_map.insert(name.clone(), ty.clone());
                self.program.globals.push(GlobalVar {
                    name,
                    ty,
                    is_static: false,
                    is_extern: false,
                    is_tls: false,
                    init: Some(GlobalInit {
                        size: sz,
                        items: vec![(0, InitItem::Bytes(data))],
                    }),
                });
                self.expect(";")?;
                continue;
            }
            if self.consume(";") {
                continue;
            }
            loop {
                let (name, ty) = self.declarator(base.clone())?;
                self.skip_trailing_attrs();
                let name = match name {
                    Some(n) => n,
                    None => return Err(self.err("expected a declarator name")),
                };
                if attr.deprecated {
                    self.deprecated_names.insert(name.clone(), String::new());
                }
                if attr.is_typedef {
                    self.typedefs.insert(name, ty);
                    if self.consume(",") {
                        continue;
                    }
                    self.skip_trailing_attrs();
                    self.expect(";")?;
                    break;
                } else if let Ty::Func(f) = ty.clone() {
                    if self.at("{") {
                        if attr.noreturn && !self.noreturn_names.contains(&name) {
                            self.noreturn_names.push(name.clone());
                        }
                        if attr.nodiscard && !self.nodiscard_names.contains(&name) {
                            self.nodiscard_names.push(name.clone());
                        }
                        self.func_def(name, f, attr.is_static, attr.is_inline)?;
                        break;
                    }
                    self.global_map.insert(name, ty);
                    self.skip_trailing_attrs();
                    self.expect(";")?;
                    break;
                } else {
                    self.global_var(name, ty, &attr)?;
                    if self.consume(",") {
                        // int a = 1, b = 2;
                        let mut a2 = DeclAttr::default();
                        a2.is_static = attr.is_static;
                        a2.is_extern = attr.is_extern;
                        a2.is_tls = attr.is_tls;
                        attr = a2;
                        continue;
                    }
                    self.skip_trailing_attrs();
                    self.expect(";")?;
                    break;
                }
            }
        }
        Ok(self.program)
    }

    fn global_var(&mut self, name: String, ty: Ty, attr: &DeclAttr) -> Result<(), String> {
        let mut ty = ty;
        // incomplete array (`T arr[] = ...`): deduce length from the initializer
        if let Ty::Array(el, n) = &ty {
            if *n == 0 {
                if let Some(len) = self.deduce_incomplete_array() {
                    ty = Ty::Array(el.clone(), len);
                }
            }
        }
        let mut init = None;
        if self.consume("=") {
            init = Some(self.global_init(&ty)?);
        }
        self.global_map.insert(name.clone(), ty.clone());
        self.program.globals.push(GlobalVar {
            name,
            ty,
            is_static: attr.is_static,
            is_extern: attr.is_extern && init.is_none(),
            is_tls: attr.is_tls,
            init,
        });
        Ok(())
    }

    fn global_init(&mut self, ty: &Ty) -> Result<GlobalInit, String> {
        let mut g = GlobalInit {
            size: size_of(ty),
            items: Vec::new(),
        };
        self.fill_init(ty, 0, &mut g)?;
        Ok(g)
    }

    /// Parse the designator chain (`.field` / `[idx]` / `[a...b]`) before a brace-list element.
    /// Returns (offset, element type, array position (next index, optional range upper bound)); returns None when not starting with a designator.
    fn parse_designator(
        &mut self,
        ty: &Ty,
        base: usize,
    ) -> Result<Option<(usize, Ty, Option<(usize, Option<usize>)>)>, String> {
        if !self.at(".") && !self.at("[") {
            return Ok(None);
        }
        let mut off = base;
        let mut cur = ty.clone();
        let mut arr_index: Option<(usize, Option<usize>)> = None;
        loop {
            if self.consume(".") {
                let name = self.next().text;
                let sd = match &cur {
                    Ty::Struct(s) | Ty::Union(s) => s.clone(),
                    _ => return Err(self.err("'.' on a non-struct type")),
                };
                let m = sd
                    .members
                    .borrow()
                    .iter()
                    .find(|m| m.name == name)
                    .cloned()
                    .ok_or_else(|| self.err(&format!("no member named '{}'", name)))?;
                off += m.offset;
                cur = m.ty;
            } else if self.consume("[") {
                let lo = self.const_expr()?;
                let hi = if self.consume("...") {
                    Some(self.const_expr()?)
                } else {
                    None
                };
                self.expect("]")?;
                let el = match &cur {
                    Ty::Array(e, _) => (**e).clone(),
                    _ => return Err(self.err("'[' on a non-array type")),
                };
                let idx = lo.max(0) as usize;
                off += idx * size_of(&el);
                cur = el;
                arr_index = Some((idx, hi.map(|h| h.max(0) as usize)));
            } else {
                break;
            }
        }
        let _ = self.consume("=");
        Ok(Some((off, cur, arr_index)))
    }

    fn fill_init(&mut self, ty: &Ty, off: usize, g: &mut GlobalInit) -> Result<(), String> {
        match ty {
            Ty::Array(el, n) => {
                if **el == Ty::Char && self.peek().kind == TokKind::Str {
                    let bytes = self.next().bytes;
                    let mut data = vec![0u8; *n];
                    for i in 0..*n {
                        data[i] = *bytes.get(i).unwrap_or(&0);
                    }
                    g.items.push((off, InitItem::Bytes(data)));
                    return Ok(());
                }
                if !self.consume("{") {
                    return Err(self.err("array initializer must be a brace list or a string"));
                }
                let esz = size_of(el);
                let mut i = 0usize;
                loop {
                    if self.consume("}") {
                        break;
                    }
                    match self.parse_designator(ty, off)? {
                        Some((off2, elty, loc)) => {
                            if let Some((lo, Some(hi))) = loc {
                                // GNU range [lo...hi]: the scalar value is written repeatedly to each index
                                let e = self.assign_expr()?;
                                let v = const_eval(&e)
                                    .ok_or_else(|| self.err("initializer must be a constant expression"))?;
                                let sz = size_of(&elty);
                                for k in lo..=hi {
                                    let mut data = vec![0u8; sz];
                                    for j in 0..sz {
                                        data[j] = ((v >> (8 * j)) & 0xff) as u8;
                                    }
                                    g.items.push((off2 + (k - lo) * esz, InitItem::Bytes(data)));
                                }
                                i = hi + 1;
                            } else {
                                self.fill_init(&elty, off2, g)?;
                                if let Some((k, _)) = loc {
                                    i = k + 1;
                                }
                            }
                        }
                        None => {
                            if i < *n {
                                self.fill_init(el, off + i * esz, g)?;
                            } else {
                                let _ = self.assign_expr()?;
                            }
                            i += 1;
                        }
                    }
                    if !self.consume(",") {
                        self.expect("}")?;
                        break;
                    }
                }
                Ok(())
            }
            Ty::Struct(s) => {
                if !self.consume("{") {
                    return Err(self.err("struct initializer must be a brace list"));
                }
                let members = s.members.borrow().clone();
                let mut i = 0usize;
                loop {
                    if self.consume("}") {
                        break;
                    }
                    match self.parse_designator(ty, off)? {
                        Some((off2, elty, _)) => {
                            self.fill_init(&elty, off2, g)?;
                            if let Some(m) = members.iter().find(|m| m.offset == off2 - off) {
                                if let Some(pos) = members.iter().position(|x| x.name == m.name) {
                                    i = pos + 1;
                                }
                            }
                        }
                        None => {
                            if i < members.len() {
                                let m = &members[i];
                                self.fill_init(&m.ty, off + m.offset, g)?;
                            }
                            i += 1;
                        }
                    }
                    if !self.consume(",") {
                        self.expect("}")?;
                        break;
                    }
                }
                Ok(())
            }
            Ty::Union(_) => {
                if !self.consume("{") {
                    return Err(self.err("union initializer must be a brace list"));
                }
                if !self.at("}") {
                    let mem = match ty {
                        Ty::Union(u) => u.members.borrow().first().cloned(),
                        _ => None,
                    };
                    if let Some(m) = mem {
                        self.fill_init(&m.ty, off + m.offset, g)?;
                    }
                }
                while !self.consume("}") {
                    self.next();
                }
                Ok(())
            }
            _ => {
                if matches!(ty, Ty::Int128 | Ty::Unsigned128) {
                    let e = self.assign_expr()?;
                    let (hi, lo) = const_eval128(&e)
                        .ok_or_else(|| self.err("global initializer must be a constant expression"))?;
                    let mut lbytes = vec![0u8; 8];
                    let mut hbytes = vec![0u8; 8];
                    for k in 0..8 {
                        lbytes[k] = ((lo >> (8 * k)) & 0xff) as u8;
                        hbytes[k] = ((hi >> (8 * k)) & 0xff) as u8;
                    }
                    g.items.push((off, InitItem::Bytes(lbytes)));
                    g.items.push((off + 8, InitItem::Bytes(hbytes)));
                    return Ok(());
                }
                if size_of(ty) > 8 && ty.is_integer() {
                    return Err(self.err("__int128 global initializer not supported"));
                }
                if self.peek().kind == TokKind::Str && ty.is_ptr() {
                    let bytes = self.next().bytes;
                    let label = self.intern_string(bytes);
                    g.items.push((off, InitItem::Sym(label)));
                    return Ok(());
                }
                let e = self.assign_expr()?;
                match &e.kind {
                    NodeKind::Addr(inner) => {
                        if let NodeKind::Global(n) = &inner.kind {
                            g.items.push((off, InitItem::Sym(n.clone())));
                            return Ok(());
                        }
                    }
                    NodeKind::FuncAddr(n) => {
                        g.items.push((off, InitItem::Sym(n.clone())));
                        return Ok(());
                    }
                    NodeKind::Global(n) if ty.is_ptr() => {
                        g.items.push((off, InitItem::Sym(n.clone())));
                        return Ok(());
                    }
                    _ => {}
                }
                if ty.is_long_double() {
                    // Store the initializer as a true 80-bit x87 constant so the
                    // object is valid for any reader of the section.
                    let d = match &e.kind {
                        NodeKind::Float(x) => *x,
                        _ => {
                            let iv = const_eval(&e).ok_or_else(|| {
                                self.err("global initializer must be a constant expression")
                            })?;
                            iv as f64
                        }
                    };
                    g.items.push((
                        off,
                        InitItem::Bytes(crate::types::f64_to_x87(d).to_vec()),
                    ));
                    return Ok(());
                }
                if *ty == Ty::Double || ty.is_float() {
                    let d = match &e.kind {
                        NodeKind::Float(x) => *x,
                        _ => {
                            let iv = const_eval(&e).ok_or_else(|| {
                                self.err("global initializer must be a constant expression")
                            })?;
                            iv as f64
                        }
                    };
                    g.items
                        .push((off, InitItem::Bytes(d.to_bits().to_le_bytes().to_vec())));
                    return Ok(());
                }
                let mut v = const_eval(&e)
                    .ok_or_else(|| self.err("global initializer must be a constant expression"))?;
                // A `_BitInt(N)` initializer is the value wrapped to N bits; the
                // stored bytes must therefore carry that signed/unsigned pattern.
                if let Some(bw) = ty.bitint_width() {
                    if bw < 64 {
                        let shift = 64 - bw;
                        v = if ty.is_unsigned() {
                            v & ((1i64 << bw) - 1)
                        } else {
                            (v << shift) >> shift
                        };
                    }
                }
                let sz = size_of(ty);
                let mut data = vec![0u8; sz];
                for k in 0..sz {
                    data[k] = ((v >> (8 * k)) & 0xff) as u8;
                }
                g.items.push((off, InitItem::Bytes(data)));
                Ok(())
            }
        }
    }

    fn func_def(
        &mut self,
        name: String,
        f: Rc<FuncTy>,
        is_static: bool,
        is_inline: bool,
    ) -> Result<(), String> {
        self.scopes.clear();
        self.static_scopes.clear();
        self.cur_func = name.clone();
        self.stack_size = 0;
        self.locals_max = 0;
        self.cur_ret = f.ret.clone();
        self.locals_decl.clear();
        self.locals_used.clear();
        self.cur_saw_return = false;
        // Register the function name first so the body can call itself recursively
        self.global_map.insert(name.clone(), Ty::Func(f.clone()));
        self.push_scope();

        let mut params: Vec<(i64, Ty)> = Vec::new();
        // A structure returned by value travels through a hidden pointer that
        // the caller supplies as an extra leading argument
        let ret_slot = if f.ret.is_byref() {
            self.new_local(&Ty::Ptr(Box::new(Ty::Void)))
        } else {
            0
        };
        let sret = f.ret.is_byref() as usize;
        // Win64 saves rdi/rsi in the frame instead of pushing them, so that the
        // shadow slots and the stack arguments keep the standard offsets.
        let saved_slot = if self.abi == Abi::Win64 {
            self.new_local_bytes(16, 8)
        } else {
            0
        };
        let mut ptypes: Vec<Ty> = Vec::new();
        if sret == 1 {
            ptypes.push(Ty::Ptr(Box::new(Ty::Void)));
        }
        ptypes.extend(f.params.iter().cloned());
        let plocs = plan_args(self.abi, &ptypes, false);
        let mut li = sret;
        for (i, ty) in f.params.iter().enumerate() {
            // Floating-point parameters use xmm/d registers, numbered independently from the integer registers; 128-bit takes two slots.
            let home = self.abi == Abi::Win64 && f.variadic && !ty.is_byref();
            let off = match plocs[li] {
                // A structure always owns a frame slot: the incoming value is
                // a pointer and the callee needs somewhere to keep its copy
                _ if ty.is_byref() => self.new_local(ty),
                ArgLoc::Stack(k) => self.abi.stack_arg_off_k(k),
                // A variadic function keeps its named parameters where the
                // caller put them, so that `__va_start` can walk the slots.
                _ if home => 16 + 8 * li as i64,
                ArgLoc::Gp(_) | ArgLoc::Fp(_) => self.new_local(ty),
            };
            let nm = f.names.get(i).cloned().unwrap_or_default();
            if !nm.is_empty() {
                self.declare_local(&nm, off, ty.clone())?;
            }
            params.push((off, ty.clone()));
            li += if ty.is_int128() { 2 } else { 1 };
        }

        let body_line = self.peek().line;
        // SysV x86-64 and AAPCS64 pass unnamed arguments in registers, so a
        // variadic function needs a register save area plus the descriptor that
        // `va_start` copies out. Both live in one block of the frame, and the
        // identifier `__rcc__va` only exists to give the header macro its
        // address. AAPCS32 keeps the same idea with four integer registers and
        // eight floating ones.
        let va_slot = if f.variadic
            && (self.abi == Abi::SysV || self.abi == Abi::A64 || self.abi == Abi::Arm7)
        {
            let bytes = if self.abi == Abi::Arm7 { 104 } else { 224 };
            let off = self.new_local_bytes(bytes, 16);
            self.declare_local("__rcc__va", off, Ty::Ptr(Box::new(Ty::Char)))?;
            off
        } else {
            0
        };
        self.expect("{")?;
        let body = self.compound_after_open()?;
        self.pop_scope();

        if self.warn_unused_var {
            for n in &self.locals_decl {
                if !self.locals_used.contains(n) {
                    self.program
                        .warnings
                        .push(format!("unused variable '{}'", n));
                }
            }
        }
        let body_terminates = self.stmt_terminates(&body);
        if self.warn_return_type && f.ret != Ty::Void && !self.cur_saw_return && !body_terminates {
            self.program
                .warnings
                .push("control reaches end of non-void function".to_string());
        }

        self.global_map.insert(name.clone(), Ty::Func(f.clone()));
        self.program.funcs.push(Function {
            name,
            ret: f.ret.clone(),
            params,
            stack_size: self.locals_max,
            ret_slot,
            body,
            is_static,
            is_inline,
            variadic: f.variadic,
            va_slot,
            saved_slot,
            line: body_line,
        });
        Ok(())
    }

    /// True when a statement is a terminator: an explicit return, a call to a
    /// `[[noreturn]]` function, or (recursively) a block ending in one.
    fn stmt_terminates(&self, s: &Stmt) -> bool {
        match s {
            Stmt::Return(_) => true,
            Stmt::Block(v) => v.last().map(|x| self.stmt_terminates(x)).unwrap_or(false),
            Stmt::Expr(e) => matches!(
                &e.kind,
                NodeKind::Call { name, .. } if self.noreturn_names.contains(name)
            ) || matches!(&e.kind, NodeKind::Unreachable),
            _ => false,
        }
    }

    // ---------- statements ----------

    fn compound_after_open(&mut self) -> Result<Stmt, String> {
        self.push_scope();
        let mut stmts = Vec::new();
        while !self.consume("}") {
            if self.at_eof() {
                return Err(self.err("unexpected end of file, expected '}'"));
            }
            let s = self.stmt()?;
            stmts.push(s);
        }
        self.pop_scope();
        Ok(Stmt::Block(stmts))
    }

    fn parse_static_assert(&mut self) -> Result<(), String> {
        self.next();
        self.expect("(")?;
        let cond = self.const_expr()?;
        self.consume(",");
        let _msg = self.primary()?;
        self.expect(")")?;
        self.expect(";")?;
        if cond == 0 {
            return Err(self.err("static assertion failed: condition evaluated to false"));
        }
        Ok(())
    }

    fn skip_asm_args(&mut self) -> Result<(), String> {
        self.expect("(")?;
        let mut depth = 1;
        while depth > 0 {
            if self.at_eof() {
                return Err(self.err("unexpected end in asm statement"));
            }
            if self.at("(") || self.at("[") || self.at("{") {
                depth += 1;
            } else if self.at(")") || self.at("]") || self.at("}") {
                depth -= 1;
                if depth == 0 {
                    self.next();
                    break;
                }
            }
            self.next();
        }
        self.expect(";")?;
        Ok(())
    }

    fn asm_string_lit(&mut self) -> String {
        let mut out = String::new();
        while self.peek().kind == TokKind::Str {
            out.push_str(&String::from_utf8_lossy(&self.next().bytes));
        }
        out
    }

    fn parse_asm_op(&mut self) -> Result<AsmOperand, String> {
        if self.at("[") {
            self.next();
            self.next(); // symbolic asm name, ignored
            self.expect("]")?;
        }
        let constraint = if self.peek().kind == TokKind::Str {
            self.asm_string_lit()
        } else {
            String::new()
        };
        let mut expr = None;
        if self.at("(") {
            self.next();
            expr = Some(self.expr()?);
            self.expect(")")?;
        }
        Ok(AsmOperand { constraint, expr })
    }

    fn parse_asm_section(&mut self) -> Result<Vec<AsmOperand>, String> {
        let mut v: Vec<AsmOperand> = Vec::new();
        while !self.at_eof() && !self.at(")") && !self.at(":") {
            v.push(self.parse_asm_op()?);
            if self.at(",") {
                self.next();
            }
        }
        Ok(v)
    }

    /// Recognize the inline-asm subset the codegen can bind and emit. Operand
    /// constraints cover register (`r`), register-or-memory (`rm`), memory
    /// (`m`/`=m`/`+m`), general-purpose (`g`), immediate (`I`) and the matching
    /// constraint `0`. Anything outside the recognized instruction families
    /// stays on the explicit unsupported diagnostic path.
    fn constraint_ok(c: &str) -> bool {
        if c.trim() == "0" {
            return true;
        }
        let core = c.trim_matches('=').trim_matches('+').trim_matches('&');
        !core.is_empty()
            && (core.contains('r') || core.contains('m') || core.contains('g') || core.contains('I'))
    }

    fn asm_supported(stmt: &AsmStmt) -> bool {
        if stmt.outputs.len() > 1 || stmt.inputs.len() > 3 {
            return false;
        }
        for out in &stmt.outputs {
            if out.expr.is_none() || !Self::constraint_ok(&out.constraint) {
                return false;
            }
        }
        for inp in &stmt.inputs {
            if inp.expr.is_none() && inp.constraint.trim() != "0" {
                return false;
            }
            if !Self::constraint_ok(&inp.constraint) {
                return false;
            }
        }
        let t = stmt.template.to_ascii_lowercase();
        let families = [
            "bsf", "bsr", "bt", "bts", "btr", "btc", "or", "and", "xor", "lock",
            "sbb", "cmovz", "cmovnz", "cmove", "cmovne", "setc", "setnc", "setb",
            "setae", "sete", "setne",
        ];
        if !families.iter().any(|f| t.contains(f)) {
            return false;
        }
        // Calls, jumps and conditional branches to numeric local labels are not
        // bound yet; keep them on the explicit unsupported diagnostic path.
        if t.contains("call") || t.contains("jmp") || t.contains("jnz") || t.contains("jz") {
            return false;
        }
        // Newline-separated blocks are not bound; `;`-separated statements are
        // split later by the codegen and stay supported.
        let lines: Vec<&str> = t.split('\n').filter(|l| !l.trim().is_empty()).collect();
        if lines.len() > 1 {
            return false;
        }
        true
    }

    fn parse_asm_stmt(&mut self) -> Result<Stmt, String> {
        self.next(); // asm / __asm__
        let mut volatile = false;
        if self.at("volatile") || self.at("__volatile__") {
            self.next();
            volatile = true;
        }
        let mut has_goto = false;
        if self.at("goto") {
            self.next();
            has_goto = true;
        }
        if has_goto {
            // asm goto binds label operands; conservative swallow. The warning
            // is deferred to codegen for a function that is actually emitted.
            self.skip_asm_args()?;
            let stmt = AsmStmt {
                template: String::new(),
                outputs: Vec::new(),
                inputs: Vec::new(),
                clobbers: Vec::new(),
                volatile: true,
                unsupported: true,
                is_goto: true,
                alt: false,
            };
            return Ok(Stmt::Asm(stmt));
        }
        self.expect("(")?;

        let template = if self.peek().kind == TokKind::Str {
            self.asm_string_lit()
        } else {
            String::new()
        };

        let outputs = if self.at(":") {
            self.next();
            self.parse_asm_section()?
        } else {
            Vec::new()
        };
        let inputs = if self.at(":") {
            self.next();
            self.parse_asm_section()?
        } else {
            Vec::new()
        };
        let clobber_ops = if self.at(":") {
            self.next();
            self.parse_asm_section()?
        } else {
            Vec::new()
        };
        let clobbers: Vec<String> = clobber_ops
            .into_iter()
            .map(|o| o.constraint)
            .filter(|c| !c.is_empty())
            .collect();
        self.expect(")")?;
        self.expect(";")?;

        let alt = template.contains(".altinstructions")
            || template.contains("altinstr_replacement")
            || template.contains("661:");

        let mut stmt = AsmStmt {
            template,
            outputs,
            inputs,
            clobbers,
            volatile,
            unsupported: false,
            is_goto: false,
            alt,
        };
        stmt.unsupported = !Self::asm_supported(&stmt);
        Ok(Stmt::Asm(stmt))
    }

    fn stmt(&mut self) -> Result<Stmt, String> {
        self.absorb_pragma_pack();
        if self.peek().text == "asm" || self.peek().text == "__asm__" {
            return self.parse_asm_stmt();
        }
        let stmt_attrs = if self.at("[") && self.peek_at(1).is("[") {
            self.parse_std_attr_list()
        } else {
            Vec::new()
        };
        if self.peek().text == "_Static_assert" || self.peek().text == "static_assert" {
            self.parse_static_assert()?;
            return Ok(Stmt::Null);
        }
        if self.consume(";") {
            return Ok(Stmt::Null);
        }
        if self.consume("{") {
            return self.compound_after_open();
        }
        if self.at("return") {
            self.next();
            self.cur_saw_return = true;
            if self.consume(";") {
                return Ok(Stmt::Return(None));
            }
            let e = self.expr()?;
            self.expect(";")?;
            if matches!(self.cur_ret, Ty::Void) {
                return Err(self.err("a void function cannot return a value"));
            }
            return Ok(Stmt::Return(Some(e)));
        }
        if self.consume("if") {
            self.expect("(")?;
            let c = self.expr()?;
            self.expect(")")?;
            let t = Box::new(self.stmt()?);
            let e = if self.consume("else") {
                Some(Box::new(self.stmt()?))
            } else {
                None
            };
            return Ok(Stmt::If { c, t, e });
        }
        if self.consume("while") {
            self.expect("(")?;
            let c = self.expr()?;
            self.expect(")")?;
            let body = Box::new(self.stmt()?);
            return Ok(Stmt::While { c, body });
        }
        if self.consume("do") {
            let body = Box::new(self.stmt()?);
            if !self.consume("while") {
                return Err(self.err("expected 'while' after do body"));
            }
            self.expect("(")?;
            let c = self.expr()?;
            self.expect(")")?;
            self.expect(";")?;
            return Ok(Stmt::DoWhile { body, c });
        }
        if self.consume("for") {
            self.expect("(")?;
            self.push_scope();
            let init = if self.consume(";") {
                None
            } else if self.is_typename_at(self.pos) {
                let v = self.declaration(Vec::new())?;
                Some(Box::new(Stmt::Block(v)))
            } else {
                let e = self.expr()?;
                self.expect(";")?;
                Some(Box::new(Stmt::Expr(e)))
            };
            let cond = if self.at(";") {
                None
            } else {
                Some(self.expr()?)
            };
            self.expect(";")?;
            let inc = if self.at(")") {
                None
            } else {
                Some(self.expr()?)
            };
            self.expect(")")?;
            let body = Box::new(self.stmt()?);
            self.pop_scope();
            return Ok(Stmt::For {
                init,
                cond,
                inc,
                body,
            });
        }
        if self.consume("switch") {
            self.expect("(")?;
            let c = self.expr()?;
            self.expect(")")?;
            self.switch_stack.push(SwitchCtx {
                cases: Vec::new(),
                default: None,
            });
            let body = Box::new(self.stmt()?);
            let ctx = self.switch_stack.pop().unwrap();
            return Ok(Stmt::Switch {
                c,
                cases: ctx.cases,
                default: ctx.default,
                body,
            });
        }
        if self.consume("case") {
            let v = self.const_expr()?;
            // GNU case range: `case lo ... hi:`; the range upper bound is folded into the same label for now.
            if self.at("...") {
                self.next();
                let _hi = self.const_expr()?;
            }
            self.expect(":")?;
            let id = self.new_label();
            match self.switch_stack.last_mut() {
                Some(ctx) => ctx.cases.push((v, id)),
                None => return Err(self.err("'case' outside switch")),
            }
            return Ok(Stmt::Case(id));
        }
        if self.consume("default") {
            self.expect(":")?;
            let id = self.new_label();
            match self.switch_stack.last_mut() {
                Some(ctx) => {
                    if ctx.default.is_some() {
                        return Err(self.err("duplicate 'default'"));
                    }
                    ctx.default = Some(id);
                }
                None => return Err(self.err("'default' outside switch")),
            }
            return Ok(Stmt::Case(id));
        }
        if self.consume("break") {
            self.expect(";")?;
            return Ok(Stmt::Break);
        }
        if self.consume("continue") {
            self.expect(";")?;
            return Ok(Stmt::Continue);
        }
        if self.consume("goto") {
            let name = self.next();
            if !name.is_ident() {
                return Err(self.err("expected label name after 'goto'"));
            }
            self.expect(";")?;
            return Ok(Stmt::Goto(name.text));
        }
        // Label: ident ':' where the following token is not ':' (that would be a ternary)
        if self.peek().is_ident()
            && self.peek_at(1).kind == TokKind::Punct
            && self.peek_at(1).text == ":"
        {
            let name = self.next().text;
            self.next();
            return Ok(Stmt::Label(name));
        }
        if self.is_typename_at(self.pos) {
            let v = self.declaration(stmt_attrs)?;
            return Ok(Stmt::Block(v));
        }
        let e = self.expr()?;
        self.expect(";")?;
        if let NodeKind::Call { name, .. } = &e.kind {
            if self.nodiscard_names.contains(name) {
                self.program.warnings.push(format!(
                    "ignoring return value of '{}', declared with attribute 'nodiscard'",
                    name
                ));
            }
        }
        Ok(Stmt::Expr(e))
    }

    fn declaration(&mut self, prefix_attrs: Vec<String>) -> Result<Vec<Stmt>, String> {
        let mut std_attrs = self.parse_std_attr_list();
        std_attrs.extend(prefix_attrs);
        let mut attr = DeclAttr::default();
        attr.deprecated = std_attrs.iter().any(|a| a == "deprecated");
        attr.noreturn = std_attrs.iter().any(|a| a == "noreturn");
        attr.maybe_unused = std_attrs.iter().any(|a| a == "maybe_unused" || a == "__maybe_unused");
        attr.nodiscard = std_attrs.iter().any(|a| a == "nodiscard");
        let base = self.declspec(&mut attr)?;
        let mut out: Vec<Stmt> = Vec::new();
        if self.consume(";") {
            return Ok(out);
        }
        if attr.is_auto {
            // C23 `auto` type deduction. Only the simple `auto name = expr`
            // form is implemented; fancier declarators get an explicit block.
            if !self.peek().is_ident() {
                return Err(self.err("auto: expected a variable name"));
            }
            let name = self.next().text;
            if self.at("(") || self.at("[") || self.at("*") {
                return Err(self.err(
                    "auto: pointer/array/function declarators are not supported yet",
                ));
            }
            if !self.consume("=") {
                return Err(self.err("auto declaration requires an initializer"));
            }
            let init = self.assign_expr()?;
            let dty = init.ty.decay();
            let off = self.new_local(&dty);
            self.declare_local(&name, off, dty.clone())?;
            if !attr.maybe_unused {
                self.note_local_decl(&name);
            }
            let lhs = self.local_node(off, dty.clone());
            out.push(Stmt::Expr(Node {
                ty: dty.clone(),
                kind: NodeKind::Assign {
                    lhs: Box::new(lhs),
                    rhs: Box::new(init),
                },
            }));
            if self.consume(",") {
                return Err(self.err("auto: multiple declarators are not supported yet"));
            }
            self.expect(";")?;
            return Ok(out);
        }
        if attr.is_constexpr {
            // C23 `constexpr` object: scalar, block scope, constant initializer.
            if !self.peek().is_ident() {
                return Err(self.err("constexpr: expected a variable name"));
            }
            let name = self.next().text;
            if self.at("(") || self.at("[") || self.at("*") {
                return Err(self.err(
                    "constexpr: only simple scalar objects are supported",
                ));
            }
            if !self.consume("=") {
                return Err(self.err("constexpr object requires an initializer"));
            }
            let init = self.assign_expr()?;
            let v = const_eval(&init)
                .ok_or_else(|| self.err("constexpr initializer must be a constant expression"))?;
            self.constexpr_map.insert(name.clone(), v);
            let off = self.new_local(&base);
            self.declare_local(&name, off, base.clone())?;
            if !attr.maybe_unused {
                self.note_local_decl(&name);
            }
            let lhs = self.local_node(off, base.clone());
            out.push(Stmt::Expr(Node {
                ty: base.clone(),
                kind: NodeKind::Assign {
                    lhs: Box::new(lhs),
                    rhs: Box::new(self.num(v, base.clone())),
                },
            }));
            if self.consume(",") {
                return Err(self.err("constexpr: multiple declarators are not supported yet"));
            }
            self.expect(";")?;
            return Ok(out);
        }
        loop {
            let (name, mut ty) = self.declarator(base.clone())?;
            let name = match name {
                Some(n) => n,
                None => return Err(self.err("expected variable name")),
            };
            if attr.deprecated {
                self.deprecated_names.insert(name.clone(), String::new());
            }
            // incomplete array (`T arr[] = ...`): deduce length from the initializer
            if let Ty::Array(el, n) = &ty {
                if *n == 0 {
                    if let Some(len) = self.deduce_incomplete_array() {
                        ty = Ty::Array(el.clone(), len);
                    }
                }
            }
            if let Some(sz) = self.pending_vla.take() {
                // Variable length array: allocate the storage on the stack at
                // run time and keep the resulting pointer in a hidden local
                let el = match &ty {
                    Ty::Array(el, _) => (**el).clone(),
                    _ => Ty::Int,
                };
                let esz = size_of(&el).max(1) as i64;
                let cnt_off = self.new_local(&Ty::Long);
                let ptr_off = self.new_local(&Ty::Ptr(Box::new(el.clone())));
                let cnt_lhs = self.local_node(cnt_off, Ty::Long);
                out.push(Stmt::Expr(Node {
                    ty: Ty::Long,
                    kind: NodeKind::Assign {
                        lhs: Box::new(cnt_lhs.clone()),
                        rhs: Box::new(sz),
                    },
                }));
                let bytes = self.mk(
                    BinOp::Mul,
                    cnt_lhs,
                    self.num(esz, Ty::Long),
                    Ty::Long,
                );
                let call = Node {
                    kind: NodeKind::Call {
                        name: "__rcc_vla".to_string(),
                        args: vec![bytes],
                        ret: Ty::Ptr(Box::new(el.clone())),
                        variadic: false,
                    },
                    ty: Ty::Ptr(Box::new(el.clone())),
                };
                let ptr_lhs = self.local_node(ptr_off, Ty::Ptr(Box::new(el.clone())));
                out.push(Stmt::Expr(Node {
                    ty: Ty::Ptr(Box::new(el.clone())),
                    kind: NodeKind::Assign {
                        lhs: Box::new(ptr_lhs),
                        rhs: Box::new(call),
                    },
                }));
                self.declare_local(&name, ptr_off, Ty::Ptr(Box::new(el)))?;
            } else if attr.is_typedef {
                self.typedefs.insert(name, ty);
            } else if let Ty::Func(_) = ty {
                self.global_map.insert(name, ty);
            } else if attr.is_static || attr.is_tls {
                // Block-scope static: give it its own private symbol so the
                // value survives across calls
                self.static_count += 1;
                let sym = format!(".L.st.{}.{}.{}", self.cur_func, name, self.static_count);
                let sty = ty.clone();
                let mut ginit = None;
                if self.consume("=") {
                    ginit = Some(self.global_init(&sty)?);
                }
                self.program.globals.push(GlobalVar {
                    name: sym.clone(),
                    ty: sty.clone(),
                    is_static: true,
                    is_extern: false,
                    is_tls: attr.is_tls,
                    init: ginit,
                });
                self.declare_static(&name, sym, sty);
            } else {
                let off = self.new_local(&ty);
                self.declare_local(&name, off, ty.clone())?;
                if !attr.maybe_unused {
                    self.note_local_decl(&name);
                }
                if self.consume("=") {
                    let init = self.local_init(off, &ty)?;
                    out.extend(init);
                }
            }
            if !self.consume(",") {
                break;
            }
        }
        self.expect(";")?;
        Ok(out)
    }

    fn local_node(&self, off: i64, ty: Ty) -> Node {
        Node {
            kind: NodeKind::Local(off),
            ty,
        }
    }

    fn local_init(&mut self, off: i64, ty: &Ty) -> Result<Vec<Stmt>, String> {
        // char arrays are initialized with a string
        if let Ty::Array(el, n) = ty {
            if **el == Ty::Char && self.peek().kind == TokKind::Str {
                let bytes = self.next().bytes;
                let mut out = Vec::new();
                for i in 0..*n {
                    let b = *bytes.get(i).unwrap_or(&0) as i64;
                    out.push(self.mk_store(off + i as i64, Ty::Char, b));
                }
                return Ok(out);
            }
        }

        if self.consume("{") {
            return match ty {
                Ty::Array(el, n) => {
                    let esz = size_of(el) as i64;
                    let mut out = Vec::new();
                    let mut inited = vec![false; *n];
                    let mut i = 0i64;
                    loop {
                        if self.consume("}") {
                            break;
                        }
                        match self.parse_designator(ty, off as usize)? {
                            Some((off2, elty, loc)) => {
                                if let Some((lo, Some(hi))) = loc {
                                    let e = self.assign_expr()?;
                                    let v = const_eval(&e).unwrap_or(0);
                                    for k in lo..=hi {
                                        out.push(self.mk_store(off2 as i64 + (k - lo) as i64 * esz, elty.clone(), v));
                                        if k < *n {
                                            inited[k] = true;
                                        }
                                    }
                                    i = hi as i64 + 1;
                                } else {
                                    let s = self.local_init(off2 as i64, &elty)?;
                                    out.extend(s);
                                    if let Some((k, _)) = loc {
                                        if k < *n {
                                            inited[k] = true;
                                        }
                                        i = k as i64 + 1;
                                    }
                                }
                            }
                            None => {
                                if i < *n as i64 {
                                    let s = self.local_init(off + i * esz, el)?;
                                    out.extend(s);
                                    inited[i as usize] = true;
                                } else {
                                    let _ = self.assign_expr()?;
                                }
                                i += 1;
                            }
                        }
                        if !self.consume(",") {
                            self.expect("}")?;
                            break;
                        }
                    }
                    for k in 0..*n {
                        if !inited[k] {
                            out.extend(self.zero_bytes(off + k as i64 * esz, esz as usize));
                        }
                    }
                    Ok(out)
                }
                Ty::Struct(sd) => {
                    let members = sd.members.borrow().clone();
                    let mut out = Vec::new();
                    let mut inited = vec![false; members.len()];
                    let mut i = 0usize;
                    loop {
                        if self.consume("}") {
                            break;
                        }
                        match self.parse_designator(ty, off as usize)? {
                            Some((off2, elty, _)) => {
                                let st = self.local_init(off2 as i64, &elty)?;
                                out.extend(st);
                                if let Some(m) = members.iter().find(|m| m.offset == off2 - off as usize) {
                                    if let Some(pos) = members.iter().position(|x| x.name == m.name) {
                                        inited[pos] = true;
                                        i = pos + 1;
                                    }
                                }
                            }
                            None => {
                                if i < members.len() {
                                    let m = &members[i];
                                    let st = self.local_init(off + m.offset as i64, &m.ty)?;
                                    out.extend(st);
                                    inited[i] = true;
                                }
                                i += 1;
                            }
                        }
                        if !self.consume(",") {
                            self.expect("}")?;
                            break;
                        }
                    }
                    for k in 0..members.len() {
                        if !inited[k] {
                            let m = &members[k];
                            out.extend(self.zero_bytes(off + m.offset as i64, size_of(&m.ty)));
                        }
                    }
                    Ok(out)
                }
                Ty::Union(u) => {
                    let mut out = Vec::new();
                    if !self.at("}") {
                        if let Some(m) = u.members.borrow().first().cloned() {
                            out.extend(self.local_init(off, &m.ty)?);
                        }
                    }
                    while !self.consume("}") {
                        self.next();
                    }
                    Ok(out)
                }
                _ => {
                    // scalar wrapped in braces
                    let e = self.assign_expr()?;
                    let lhs = self.local_node(off, ty.clone());
                    let assign = Node {
                        ty: ty.clone(),
                        kind: NodeKind::Assign {
                            lhs: Box::new(lhs),
                            rhs: Box::new(e),
                        },
                    };
                    while !self.consume("}") {
                        self.next();
                    }
                    Ok(vec![Stmt::Expr(assign)])
                }
            };
        }

        let e = self.assign_expr()?;
        let lhs = self.local_node(off, ty.clone());
        if self.warn_trunc
            && ty.is_integer()
            && e.ty.is_integer()
            && !matches!(e.kind, NodeKind::Cast(_))
            && size_of(&e.ty) > size_of(ty)
        {
            self.program.warnings.push(format!(
                "implicit conversion truncates from '{}' to '{}'",
                e.ty.describe(),
                ty.describe()
            ));
        }
        Ok(vec![Stmt::Expr(Node {
            ty: ty.clone(),
            kind: NodeKind::Assign {
                lhs: Box::new(lhs),
                rhs: Box::new(e),
            },
        })])
    }

    fn mk_store(&self, off: i64, ty: Ty, v: i64) -> Stmt {
        let lhs = self.local_node(off, ty.clone());
        Stmt::Expr(Node {
            ty: ty.clone(),
            kind: NodeKind::Assign {
                lhs: Box::new(lhs),
                rhs: Box::new(Node {
                    kind: NodeKind::Num(v),
                    ty: ty.clone(),
                }),
            },
        })
    }

    // C requires the unmentioned part of a partly initialized local aggregate to
    // start out as zero. Byte stores keep it type independent.
    fn zero_bytes(&self, off: i64, n: usize) -> Vec<Stmt> {
        let mut out = Vec::new();
        for k in 0..n {
            out.push(self.mk_store(off + k as i64, Ty::Char, 0));
        }
        out
    }

    // ---------- expressions ----------

    fn num(&self, v: i64, ty: Ty) -> Node {
        Node {
            kind: NodeKind::Num(v),
            ty,
        }
    }

    fn mk(&self, op: BinOp, lhs: Node, rhs: Node, ty: Ty) -> Node {
        if let (NodeKind::Num(a), NodeKind::Num(b)) = (&lhs.kind, &rhs.kind) {
            if let Some(v) = fold(op, *a, *b) {
                return Node {
                    kind: NodeKind::Num(v),
                    ty,
                };
            }
        }
        Node {
            kind: NodeKind::Bin {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            },
            ty,
        }
    }

    fn scale(&self, n: Node, size: i64) -> Node {
        if size == 1 {
            return n;
        }
        let k = self.num(size, Ty::Long);
        self.mk(BinOp::Mul, n, k, Ty::Long)
    }

    fn bswap_node(&self, e: Node, bytes: usize) -> Node {
        let ty = e.ty.clone();
        let mut result: Option<Node> = None;
        for i in 0..bytes {
            let in_shift = (i * 8) as i64;
            let out_shift = ((bytes - 1 - i) * 8) as i64;
            let byte = self.mk(
                BinOp::BitAnd,
                self.mk(BinOp::Shr, e.clone(), self.num(in_shift, Ty::Long), ty.clone()),
                self.num(0xff, Ty::Long),
                ty.clone(),
            );
            let term = self.mk(BinOp::Shl, byte, self.num(out_shift, Ty::Long), ty.clone());
            result = Some(match result {
                Some(r) => self.mk(BinOp::BitOr, r, term, ty.clone()),
                None => term,
            });
        }
        result.unwrap()
    }

    fn to_double(&self, n: Node) -> Node {
        if n.ty.is_float() {
            return n;
        }
        Node {
            kind: NodeKind::Cast(Box::new(n)),
            ty: Ty::Double,
        }
    }

    fn to_long_double(&self, n: Node) -> Node {
        if n.ty.is_long_double() {
            return n;
        }
        Node {
            kind: NodeKind::Cast(Box::new(n)),
            ty: Ty::LongDouble,
        }
    }

    fn new_bin(&mut self, op: BinOp, lhs: Node, rhs: Node) -> Result<Node, String> {
        let lt = lhs.ty.decay();
        let rt = rhs.ty.decay();

        // 80-bit long double wins over double in the usual arithmetic
        // conversions; comparisons still produce an int.
        if lt.is_long_double() || rt.is_long_double() {
            let l = self.to_long_double(lhs);
            let r = self.to_long_double(rhs);
            let ty = match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le => Ty::Int,
                _ => Ty::LongDouble,
            };
            return Ok(self.mk(op, l, r, ty));
        }

        // Floating point: both sides are first promoted to double for arithmetic and comparison
        if lt.is_float() || rt.is_float() {
            let l = self.to_double(lhs);
            let r = self.to_double(rhs);
            let ty = match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le => Ty::Int,
                _ => Ty::Double,
            };
            return Ok(Node {
                kind: NodeKind::Bin {
                    op,
                    lhs: Box::new(l),
                    rhs: Box::new(r),
                },
                ty,
            });
        }

        // 128-bit arithmetic keeps the wide type (comparisons yield int).
        if lt.is_int128() || rt.is_int128() {
            let ty = match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le => Ty::Int,
                _ => lt.clone(),
            };
            return Ok(self.mk(op, lhs, rhs, ty));
        }

        match op {
            BinOp::Add => {
                if lt.is_ptr() && rt.is_integer() {
                    let sz = size_of(&lt.pointee()).max(1) as i64;
                    let r = self.scale(rhs, sz);
                    return Ok(self.mk(op, lhs, r, lt));
                }
                if lt.is_integer() && rt.is_ptr() {
                    let sz = size_of(&rt.pointee()).max(1) as i64;
                    let l = self.scale(lhs, sz);
                    return Ok(self.mk(op, l, rhs, rt));
                }
            }
            BinOp::Sub => {
                if lt.is_ptr() && rt.is_integer() {
                    let sz = size_of(&lt.pointee()).max(1) as i64;
                    let r = self.scale(rhs, sz);
                    return Ok(self.mk(op, lhs, r, lt));
                }
                if lt.is_ptr() && rt.is_ptr() {
                    let sz = size_of(&lt.pointee()).max(1) as i64;
                    let d = self.mk(op, lhs, rhs, Ty::Long);
                    if sz == 1 {
                        return Ok(d);
                    }
                    let k = self.num(sz, Ty::Long);
                    return Ok(self.mk(BinOp::Div, d, k, Ty::Long));
                }
            }
            _ => {}
        }

        let ty = if lt == Ty::Long || rt == Ty::Long {
            Ty::Long
        } else {
            Ty::Int
        };
        let ty = match op {
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le => Ty::Int,
            // clang keeps the promoted-left-operand type for shifts, and does not
            // promote `_BitInt(N)` to int there: `(_BitInt(7))1 << 6` stays 7 bits.
            BinOp::Shl | BinOp::Shr if lt.bitint_width().is_some() => lt.clone(),
            _ => ty,
        };
        Ok(self.mk(op, lhs, rhs, ty))
    }

    pub fn expr(&mut self) -> Result<Node, String> {
        let mut n = self.assign_expr()?;
        while self.consume(",") {
            let r = self.assign_expr()?;
            let ty = r.ty.clone();
            n = Node {
                kind: NodeKind::Comma(Box::new(n), Box::new(r)),
                ty,
            };
        }
        Ok(n)
    }

    fn is_assign_op(&mut self) -> Option<Option<BinOp>> {
        let ops = [
            ("=", None),
            ("+=", Some(BinOp::Add)),
            ("-=", Some(BinOp::Sub)),
            ("*=", Some(BinOp::Mul)),
            ("/=", Some(BinOp::Div)),
            ("%=", Some(BinOp::Mod)),
            ("&=", Some(BinOp::BitAnd)),
            ("|=", Some(BinOp::BitOr)),
            ("^=", Some(BinOp::BitXor)),
            ("<<=", Some(BinOp::Shl)),
            (">>=", Some(BinOp::Shr)),
        ];
        for (s, op) in ops {
            if self.at(s) {
                self.next();
                return Some(op);
            }
        }
        None
    }

    fn assign_expr(&mut self) -> Result<Node, String> {
        let lhs = self.conditional()?;
        if let Some(op) = self.is_assign_op() {
            let rhs = self.assign_expr()?;
            if !is_lvalue(&lhs) {
                return Err(self.err("left side of assignment is not an lvalue"));
            }
            match op {
                None => {
                    let ty = lhs.ty.clone();
                    if ty.is_array() {
                        return Err(self.err("cannot assign to an array"));
                    }
                    if self.warn_trunc
                        && ty.is_integer()
                        && rhs.ty.is_integer()
                        && !matches!(rhs.kind, NodeKind::Cast(_))
                        && size_of(&rhs.ty) > size_of(&ty)
                    {
                        self.program.warnings.push(format!(
                            "implicit conversion truncates from '{}' to '{}'",
                            rhs.ty.describe(),
                            ty.describe()
                        ));
                    }
                    Ok(Node {
                        kind: NodeKind::Assign {
                            lhs: Box::new(lhs),
                            rhs: Box::new(rhs),
                        },
                        ty,
                    })
                }
                Some(bop) => {
                    let v = self.new_bin(bop, lhs.clone(), rhs)?;
                    let ty = lhs.ty.clone();
                    Ok(Node {
                        kind: NodeKind::Assign {
                            lhs: Box::new(lhs),
                            rhs: Box::new(v),
                        },
                        ty,
                    })
                }
            }
        } else {
            Ok(lhs)
        }
    }

    fn conditional(&mut self) -> Result<Node, String> {
        let c = self.logor()?;
        if self.consume("?") {
            let a = self.expr()?;
            self.expect(":")?;
            let b = self.conditional()?;
            let ty = if a.ty == Ty::Void || b.ty == Ty::Void {
                Ty::Void
            } else {
                a.ty.decay()
            };
            return Ok(Node {
                kind: NodeKind::Cond {
                    c: Box::new(c),
                    a: Box::new(a),
                    b: Box::new(b),
                },
                ty,
            });
        }
        Ok(c)
    }

    fn logor(&mut self) -> Result<Node, String> {
        let mut n = self.logand()?;
        while self.consume("||") {
            let r = self.logand()?;
            n = Node {
                kind: NodeKind::LogOr(Box::new(n), Box::new(r)),
                ty: Ty::Int,
            };
        }
        Ok(n)
    }

    fn logand(&mut self) -> Result<Node, String> {
        let mut n = self.bitor()?;
        while self.consume("&&") {
            let r = self.bitor()?;
            n = Node {
                kind: NodeKind::LogAnd(Box::new(n), Box::new(r)),
                ty: Ty::Int,
            };
        }
        Ok(n)
    }

    fn bitor(&mut self) -> Result<Node, String> {
        let mut n = self.bitxor()?;
        while self.at("|") {
            self.next();
            let r = self.bitxor()?;
            n = self.new_bin(BinOp::BitOr, n, r)?;
        }
        Ok(n)
    }

    fn bitxor(&mut self) -> Result<Node, String> {
        let mut n = self.bitand()?;
        while self.at("^") {
            self.next();
            let r = self.bitand()?;
            n = self.new_bin(BinOp::BitXor, n, r)?;
        }
        Ok(n)
    }

    fn bitand(&mut self) -> Result<Node, String> {
        let mut n = self.equality()?;
        while self.at("&") {
            self.next();
            let r = self.equality()?;
            n = self.new_bin(BinOp::BitAnd, n, r)?;
        }
        Ok(n)
    }

    fn equality(&mut self) -> Result<Node, String> {
        let mut n = self.relational()?;
        loop {
            if self.consume("==") {
                let r = self.relational()?;
                n = self.new_bin(BinOp::Eq, n, r)?;
            } else if self.consume("!=") {
                let r = self.relational()?;
                n = self.new_bin(BinOp::Ne, n, r)?;
            } else {
                return Ok(n);
            }
        }
    }

    fn relational(&mut self) -> Result<Node, String> {
        let mut n = self.shift()?;
        loop {
            if self.consume("<") {
                let r = self.shift()?;
                n = self.new_bin(BinOp::Lt, n, r)?;
            } else if self.consume("<=") {
                let r = self.shift()?;
                n = self.new_bin(BinOp::Le, n, r)?;
            } else if self.consume(">") {
                let r = self.shift()?;
                n = self.new_bin(BinOp::Lt, r, n)?;
            } else if self.consume(">=") {
                let r = self.shift()?;
                n = self.new_bin(BinOp::Le, r, n)?;
            } else {
                return Ok(n);
            }
        }
    }

    fn shift(&mut self) -> Result<Node, String> {
        let mut n = self.add()?;
        loop {
            if self.consume("<<") {
                let r = self.add()?;
                n = self.new_bin(BinOp::Shl, n, r)?;
            } else if self.consume(">>") {
                let r = self.add()?;
                n = self.new_bin(BinOp::Shr, n, r)?;
            } else {
                return Ok(n);
            }
        }
    }

    fn add(&mut self) -> Result<Node, String> {
        let mut n = self.mul()?;
        loop {
            if self.consume("+") {
                let r = self.mul()?;
                n = self.new_bin(BinOp::Add, n, r)?;
            } else if self.consume("-") {
                let r = self.mul()?;
                n = self.new_bin(BinOp::Sub, n, r)?;
            } else {
                return Ok(n);
            }
        }
    }

    fn mul(&mut self) -> Result<Node, String> {
        let mut n = self.cast()?;
        loop {
            if self.consume("*") {
                let r = self.cast()?;
                n = self.new_bin(BinOp::Mul, n, r)?;
            } else if self.consume("/") {
                let r = self.cast()?;
                n = self.new_bin(BinOp::Div, n, r)?;
            } else if self.consume("%") {
                let r = self.cast()?;
                n = self.new_bin(BinOp::Mod, n, r)?;
            } else {
                return Ok(n);
            }
        }
    }

    fn cast(&mut self) -> Result<Node, String> {
        if self.at("(") && self.is_typename_at(self.pos + 1) {
            self.next();
            let mut attr = DeclAttr::default();
            let mut ty = self.declspec(&mut attr)?;
            while self.consume("*") {
                ty = Ty::Ptr(Box::new(ty));
            }
            // Allow rejecting things like (int (*)(void))
            self.expect(")")?;
            if self.at("{") {
                // compound literal: (type){ init }
                self.next();
                let mut last = None;
                while !self.at("}") {
                    self.skip_designator();
                    last = Some(self.cast()?);
                    self.consume(",");
                }
                self.expect("}")?;
                return Ok(Node {
                    kind: NodeKind::Cast(Box::new(last.unwrap())),
                    ty,
                });
            }
            let e = self.cast()?;
            return Ok(Node {
                kind: NodeKind::Cast(Box::new(e)),
                ty,
            });
        }
        self.unary()
    }

    fn unary(&mut self) -> Result<Node, String> {
        if self.consume("+") {
            return self.cast();
        }
        if self.consume("-") {
            let e = self.cast()?;
            let ty = e.ty.decay();
            return Ok(Node {
                kind: NodeKind::Un {
                    op: UnOp::Neg,
                    e: Box::new(e),
                },
                ty,
            });
        }
        if self.consume("!") {
            let e = self.cast()?;
            return Ok(Node {
                kind: NodeKind::Un {
                    op: UnOp::Not,
                    e: Box::new(e),
                },
                ty: Ty::Int,
            });
        }
        if self.consume("~") {
            let e = self.cast()?;
            let ty = e.ty.decay();
            return Ok(Node {
                kind: NodeKind::Un {
                    op: UnOp::BitNot,
                    e: Box::new(e),
                },
                ty,
            });
        }
        if self.consume("&") {
            let e = self.unary()?;
            // &func is equivalent to func (a function name already decays to a pointer)
            if matches!(e.kind, NodeKind::FuncAddr(_)) {
                return Ok(e);
            }
            if !is_lvalue(&e) {
                return Err(self.err("cannot take address of this expression"));
            }
            let ty = Ty::Ptr(Box::new(e.ty.clone()));
            return Ok(Node {
                kind: NodeKind::Addr(Box::new(e)),
                ty,
            });
        }
        if self.consume("*") {
            let e = self.cast()?;
            if !e.ty.is_ptr() && !e.ty.is_array() {
                return Err(self.err("cannot dereference a non-pointer value"));
            }
            let ty = e.ty.decay().pointee();
            return Ok(Node {
                kind: NodeKind::Deref(Box::new(e)),
                ty,
            });
        }
        if self.at("++") || self.at("--") {
            let inc = self.at("++");
            self.next();
            let e = self.unary()?;
            if !is_lvalue(&e) {
                return Err(self.err("operand of ++/-- must be an lvalue"));
            }
            let ty = e.ty.clone();
            return Ok(Node {
                kind: NodeKind::IncDec {
                    e: Box::new(e),
                    inc,
                    prefix: true,
                },
                ty,
            });
        }
        if self.at("sizeof") {
            self.next();
            if self.consume("(") {
                if self.is_typename_at(self.pos) {
                    let mut attr = DeclAttr::default();
                    let mut ty = self.declspec(&mut attr)?;
                    while self.consume("*") {
                        ty = Ty::Ptr(Box::new(ty));
                    }
                    if self.at("[") {
                        ty = self.type_suffix(ty)?;
                    }
                    self.expect(")")?;
                    return Ok(self.num(size_of(&ty) as i64, Ty::Long));
                }
                let e = self.expr()?;
                self.expect(")")?;
                return Ok(self.num(size_of(&e.ty) as i64, Ty::Long));
            }
            let e = self.unary()?;
            return Ok(self.num(size_of(&e.ty) as i64, Ty::Long));
        }
        if self.at("__alignof__") || self.at("alignof") || self.at("_Alignof") {
            self.next();
            if self.consume("(") {
                if self.is_typename_at(self.pos) {
                    let mut attr = DeclAttr::default();
                    let mut ty = self.declspec(&mut attr)?;
                    while self.consume("*") {
                        ty = Ty::Ptr(Box::new(ty));
                    }
                    if self.at("[") {
                        ty = self.type_suffix(ty)?;
                    }
                    self.expect(")")?;
                    return Ok(self.num(align_of(&ty) as i64, Ty::Long));
                }
                let e = self.expr()?;
                self.expect(")")?;
                return Ok(self.num(align_of(&e.ty) as i64, Ty::Long));
            }
            let e = self.unary()?;
            return Ok(self.num(align_of(&e.ty) as i64, Ty::Long));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Result<Node, String> {
        let mut n = self.primary()?;
        loop {
            if self.consume("[") {
                let idx = self.expr()?;
                self.expect("]")?;
                let sum = self.new_bin(BinOp::Add, n.clone(), idx)?;
                let ty = sum.ty.decay().pointee();
                if !sum.ty.decay().is_ptr() {
                    return Err(self.err("subscripted value is not an array or pointer"));
                }
                n = Node {
                    kind: NodeKind::Deref(Box::new(sum)),
                    ty,
                };
                continue;
            }
            if self.consume(".") {
                n = self.member_access(n, false)?;
                continue;
            }
            if self.consume("->") {
                n = self.member_access(n, true)?;
                continue;
            }
            if self.at("(") {
                if let Some(f) = callee_func_ty(&n.ty) {
                    self.next();
                    let mut args = Vec::new();
                    if !self.consume(")") {
                        loop {
                            args.push(self.assign_expr()?);
                            if !self.consume(",") {
                                break;
                            }
                        }
                        self.expect(")")?;
                    }
                    let callee_name = match &n.kind {
                        NodeKind::Global(s) | NodeKind::FuncAddr(s) => s.clone(),
                        _ => String::new(),
                    };
                    self.check_call_args(&callee_name, &f, &args)?;
                    n = Node {
                        kind: NodeKind::CallInd {
                            callee: Box::new(n),
                            args,
                            ret: f.ret.clone(),
                            variadic: f.variadic,
                        },
                        ty: f.ret.clone(),
                    };
                    continue;
                }
            }
            if self.at("++") || self.at("--") {
                let inc = self.at("++");
                let line = self.peek().line;
                self.next();
                if !is_lvalue(&n) {
                    return Err(format!("line {}: operand of ++/-- must be an lvalue", line));
                }
                let ty = n.ty.clone();
                n = Node {
                    kind: NodeKind::IncDec {
                        e: Box::new(n),
                        inc,
                        prefix: false,
                    },
                    ty,
                };
                continue;
            }
            return Ok(n);
        }
    }

    fn member_access(&mut self, base: Node, arrow: bool) -> Result<Node, String> {
        let (struct_ty, base) = if arrow {
            if !base.ty.is_ptr() {
                return Err(self.err("'->' requires a pointer operand"));
            }
            let inner = base.ty.decay().pointee();
            let d = Node {
                kind: NodeKind::Deref(Box::new(base)),
                ty: inner.clone(),
            };
            (inner, d)
        } else {
            (base.ty.clone(), base)
        };

        if !self.peek().is_ident() {
            return Err(self.err("expected member name"));
        }
        let name = self.next().text;

        let def = match &struct_ty {
            Ty::Struct(s) | Ty::Union(s) => s.clone(),
            _ => return Err(self.err("member access on a non-struct type")),
        };
        let m = def
            .members
            .borrow()
            .iter()
            .find(|m| m.name == name)
            .cloned()
            .ok_or_else(|| self.err(&format!("no member named '{}'", name)))?;

        Ok(Node {
            kind: NodeKind::Member {
                base: Box::new(base),
                offset: m.offset as i64,
            },
            ty: m.ty,
        })
    }

    fn primary(&mut self) -> Result<Node, String> {
        if self.consume("(") {
            if self.at("{") {
                return self.parse_stmt_expr();
            }
            if self.is_typename_at(self.pos) {
                let mut attr = DeclAttr::default();
                let mut ty = self.declspec(&mut attr)?;
                while self.consume("*") {
                    ty = Ty::Ptr(Box::new(ty));
                }
                if self.at("[") {
                    ty = self.type_suffix(ty)?;
                }
                self.expect(")")?;
                if self.at("{") {
                    // compound literal: (type){ init }
                    self.next();
                    let mut last = None;
                    while !self.at("}") {
                        self.skip_designator();
                        last = Some(self.expr()?);
                        self.consume(",");
                    }
                    self.expect("}")?;
                    return Ok(Node { kind: last.unwrap().kind, ty });
                }
            }
            let n = self.expr()?;
            self.expect(")")?;
            return Ok(n);
        }
        if self.peek().kind == TokKind::Num {
            let t = self.next();
            if t.u8c {
                return Ok(self.num(t.val, Ty::Unsigned(Box::new(Ty::Char))));
            }
            let is_hex = t.text.starts_with("0x") || t.text.starts_with("0X");
            if !is_hex && (t.text.contains('.') || t.text.contains('e') || t.text.contains('E')) {
                // A trailing L asks for long double; the value is parsed as a
                // double and converted, so bits beyond 53 stay zero.
                let want_long = t.text.ends_with('L')
                    || (t.text.ends_with('l') && !t.text.ends_with("ll"));
                let txt: String = t
                    .text
                    .trim_end_matches(['f', 'F', 'l', 'L'])
                    .chars()
                    .filter(|&c| c != '\'')
                    .collect();
                let v: f64 = txt
                    .parse()
                    .map_err(|_| self.err(&format!("bad floating literal '{}'", t.text)))?;
                return Ok(Node {
                    kind: NodeKind::Float(v),
                    ty: if want_long && matches!(self.abi, Abi::SysV) {
                        Ty::LongDouble
                    } else {
                        Ty::Double
                    },
                });
            }
            // Integer literal suffix validation: the preprocessing stage accepted pp-number loosely,
            // so here only u/U/l/L combinations are allowed; other letter suffixes get an English diagnostic.
            let core: &str = t.text.as_str();
            let rest: String = if let Some(hex) = core
                .strip_prefix("0x")
                .or_else(|| core.strip_prefix("0X"))
            {
                hex.chars()
                    .skip_while(|c| c.is_ascii_hexdigit() || *c == '\'')
                    .collect()
            } else if let Some(bin) = core.strip_prefix("0b").or_else(|| core.strip_prefix("0B")) {
                bin.chars()
                    .skip_while(|c| *c == '0' || *c == '1' || *c == '\'')
                    .collect()
            } else {
                core.chars()
                    .skip_while(|c| c.is_ascii_digit() || *c == '\'')
                    .collect()
            };
            if rest.chars().any(|c| !matches!(c, 'u' | 'U' | 'l' | 'L')) {
                return Err(self.err(&format!(
                    "invalid suffix on integer literal '{}'",
                    t.text
                )));
            }
            // A literal at or above 2^63 only fits an unsigned 64-bit type;
            // the bit pattern is stored as a negative i64 and printed by the
            // unsigned formatter
            if t.val < 0 {
                return Ok(self.num(t.val, Ty::Unsigned(Box::new(Ty::Long))));
            }
            return Ok(self.num(t.val, Ty::Int));
        }
        if self.peek().kind == TokKind::Str {
            // adjacent string literal concatenation
            let mut bytes = Vec::new();
            while self.peek().kind == TokKind::Str {
                bytes.extend(self.next().bytes);
            }
            let len = bytes.len() + 1;
            let label = self.intern_string(bytes);
            return Ok(Node {
                kind: NodeKind::Str(label),
                ty: Ty::Array(Box::new(Ty::Char), len),
            });
        }
        if self.peek().is_ident() {
            let name = self.next().text;

            if self.deprecated_names.contains_key(&name) {
                self.program
                    .warnings
                    .push(format!("'{}' is deprecated", name));
            }
            if name == "_Generic" {
                return self.parse_generic();
            }
            if self.std_c23 {
                match name.as_str() {
                    "true" => return Ok(self.num(1, Ty::Char)),
                    "false" => return Ok(self.num(0, Ty::Char)),
                    "nullptr" => {
                        return Ok(Node {
                            kind: NodeKind::Num(0),
                            ty: Ty::Ptr(Box::new(Ty::Void)),
                        })
                    }
                    _ => {}
                }
            }
            // C23 predefined identifier: the name of the enclosing function.
            if name == "__func__" && !self.cur_func.is_empty() {
                let bytes = self.cur_func.clone().into_bytes();
                let len = bytes.len() + 1;
                let label = self.intern_string(bytes);
                return Ok(Node {
                    kind: NodeKind::Str(label),
                    ty: Ty::Array(Box::new(Ty::Char), len),
                });
            }

            if matches!(
                name.as_str(),
                "__builtin_expect"
                    | "__builtin_unreachable"
                    | "__builtin_constant_p"
                    | "__builtin_types_compatible_p"
                    | "__builtin_choose_expr"
                    | "__builtin_offsetof"
                    | "__builtin_memcpy"
                    | "__builtin_memset"
                    | "__builtin_memmove"
                    | "__builtin_memcmp"
                    | "__builtin_popcount"
                    | "__builtin_popcountl"
                    | "__builtin_popcountll"
                    | "__builtin_bswap16"
                    | "__builtin_bswap32"
                    | "__builtin_bswap64"
                    | "__memory_barrier"
            ) {
                return self.parse_builtin(&name);
            }

            // Call directly by name (otherwise leave it to postfix to go through a function pointer)
            let direct = matches!(self.global_map.get(&name), Some(Ty::Func(_)))
                || matches!(
                    name.as_str(),
                    "sqrt" | "fabs" | "floor" | "ceil" | "trunc" | "round" | "fmod"
                        | "pow" | "exp" | "log" | "sin" | "cos" | "tan"
                );
            if self.at("(") && direct {
                self.next();
                let mut args = Vec::new();
                if !self.consume(")") {
                    loop {
                        args.push(self.assign_expr()?);
                        if !self.consume(",") {
                            break;
                        }
                    }
                    self.expect(")")?;
                }
                // With a prototype and not variadic: convert arguments to the parameter types (e.g. int -> double)
                if let Some(Ty::Func(ft)) = self.global_map.get(&name).cloned() {
                    // C23 `()` means `(void)`; explicit `(void)` rejects extra
                    // arguments in every standard mode.
                    if !ft.variadic
                        && args.len() > ft.params.len()
                        && (self.std_c23 || ft.void_sig)
                    {
                        return Err(format!(
                            "line {}: too many arguments to function '{}'",
                            self.peek().line,
                            name
                        ));
                    }
                    if !ft.variadic && args.len() == ft.params.len() {
                        for i in 0..args.len() {
                            let want = ft.params[i].clone();
                            let have = args[i].ty.clone();
                            let need_cast = want.is_int128()
                                || have.is_int128()
                                || want.is_float() != have.is_float()
                                || want.is_long_double() != have.is_long_double()
                                || want.bitint_width().is_some()
                                || have.bitint_width().is_some();
                            if need_cast {
                                args[i] = Node {
                                    kind: NodeKind::Cast(Box::new(args[i].clone())),
                                    ty: want,
                                };
                            }
                        }
                    }
                }
                if let Some(Ty::Func(ft)) = self.global_map.get(&name).cloned() {
                    self.check_call_args(&name, &ft, &args)?;
                }
                let (ret, variadic) = match self.global_map.get(&name).cloned() {
                    Some(Ty::Func(f)) => (f.ret.clone(), f.variadic),
                    // Built-in math functions: no declaration needed and no need to link libm
                    None if matches!(
                        name.as_str(),
                        "sqrt" | "fabs" | "floor" | "ceil" | "trunc" | "round" | "fmod"
                            | "pow" | "exp" | "log" | "sin" | "cos" | "tan"
                    ) =>
                    {
                        (Ty::Double, false)
                    }
                    _ => {
                        return Err(format!(
                            "line {}: implicit declaration of function '{}'",
                            self.peek().line,
                            name
                        ))
                    }
                };
                if variadic && self.warn_format {
                    let fmt_idx = match name.as_str() {
                        "printf" => 0,
                        "fprintf" | "sprintf" => 1,
                        "snprintf" => 2,
                        _ => usize::MAX,
                    };
                    if fmt_idx != usize::MAX && args.len() > fmt_idx {
                        if let Some(bytes) = self.str_bytes(&args[fmt_idx]) {
                            let expect = count_format_args(&bytes);
                            let have = args.len() - fmt_idx - 1;
                            if have != expect {
                                self.program.warnings.push(format!(
                                    "format '{}' expects {} arguments but {} provided",
                                    name, expect, have
                                ));
                            }
                        }
                    }
                }
                return Ok(Node {
                    kind: NodeKind::Call {
                        name,
                        args,
                        ret: ret.clone(),
                        variadic,
                    },
                    ty: ret,
                });
            }

            if let Some(v) = self.constexpr_map.get(&name) {
                return Ok(self.num(*v, Ty::Int));
            }
            if let Some(v) = self.enum_consts.get(&name) {
                return Ok(self.num(*v, Ty::Int));
            }
            if let Some((off, ty)) = self.lookup_local(&name) {
                self.mark_local_used(&name);
                return Ok(Node {
                    kind: NodeKind::Local(off),
                    ty,
                });
            }
            if let Some((sym, ty)) = self.lookup_static(&name) {
                return Ok(Node {
                    kind: NodeKind::Global(sym),
                    ty,
                });
            }
            if let Some(ty) = self.global_map.get(&name).cloned() {
                if let Ty::Func(f) = ty {
                    return Ok(Node {
                        kind: NodeKind::FuncAddr(name),
                        ty: Ty::Ptr(Box::new(Ty::Func(f))),
                    });
                }
                return Ok(Node {
                    kind: NodeKind::Global(name),
                    ty,
                });
            }
            if name == "asm" || name == "__asm__" {
                if self.peek_at(1).text == "goto" || self.peek_at(2).text == "goto" {
                    return Err(self.err(
                        "unsupported inline asm: asm goto with label outputs is not implemented",
                    ));
                }
                return Err(self.err(
                    "unsupported inline asm: asm goto label outputs are not bound (statement reached in an expression context)",
                ));
            }
            let mut msg = format!("undefined identifier '{}'", name);
            if let Some(h) = stdio_header(&name) {
                msg = format!(
                    "undefined identifier '{}' (declared in <{}>): include the header, or check that it parsed without errors",
                    name, h
                );
            }
            return Err(self.err(&msg));
        }
        Err(self.err(&format!(
            "unexpected token '{}' in expression",
            self.peek().text
        )))
    }

    fn parse_stmt_expr(&mut self) -> Result<Node, String> {
        self.push_scope();
        let mut body: Vec<Stmt> = Vec::new();
        let mut result: Option<Node> = None;
        self.expect("{")?;
        while !self.consume("}") {
            if self.at_eof() {
                return Err(self.err("unexpected end of file in statement expression"));
            }
            if self.is_typename_at(self.pos) {
                let v = self.declaration(Vec::new())?;
                body.extend(v);
            } else if self.stmt_keyword() {
                body.push(self.stmt()?);
            } else {
                let e = self.expr()?;
                if self.consume(";") {
                    body.push(Stmt::Expr(e));
                } else {
                    result = Some(e);
                    self.expect("}")?;
                    break;
                }
            }
        }
        self.pop_scope();
        self.expect(")")?;
        let ty = result.as_ref().map(|r| r.ty.clone()).unwrap_or(Ty::Void);
        Ok(Node {
            kind: NodeKind::StmtExpr {
                body,
                result: result.map(Box::new),
            },
            ty,
        })
    }

    fn parse_typeof_operand(&mut self) -> Result<Ty, String> {
        if self.consume("(") {
            let ty = if self.is_typename_at(self.pos) {
                let mut a = DeclAttr::default();
                let mut ty = self.declspec(&mut a)?;
                while self.consume("*") {
                    ty = Ty::Ptr(Box::new(ty));
                }
                ty
            } else {
                let e = self.expr()?;
                e.ty
            };
            self.expect(")")?;
            Ok(ty)
        } else if self.peek().is_ident() {
            let name = self.next().text;
            if let Some((_, t)) = self.lookup_local(&name) {
                return Ok(t);
            }
            if let Some((_, t)) = self.lookup_static(&name) {
                return Ok(t);
            }
            if let Some(t) = self.typedefs.get(&name).cloned() {
                return Ok(t);
            }
            Err(self.err(&format!("typeof: unknown identifier '{}'", name)))
        } else {
            Err(self.err("typeof: expected operand"))
        }
    }

    /// C11 `_Generic(ctrl, type: expr, ..., default: expr)`: the controlling
    /// expression is parsed only for its type; the selected association is
    /// returned and the others are parsed and discarded.
    fn parse_generic(&mut self) -> Result<Node, String> {
        self.expect("(")?;
        let ctrl = self.assign_expr()?;
        let cty = ctrl.ty.decay();
        self.expect(",")?;
        let mut default: Option<Node> = None;
        loop {
            if self.peek().is_ident() && self.peek().text == "default" {
                self.next();
                self.expect(":")?;
                default = Some(self.assign_expr()?);
            } else {
                let mut attr = DeclAttr::default();
                let mut ty = self.declspec(&mut attr)?;
                while self.consume("*") {
                    ty = Ty::Ptr(Box::new(ty));
                }
                if self.at("[") {
                    ty = self.type_suffix(ty)?;
                }
                self.expect(":")?;
                let e = self.assign_expr()?;
                if ty_compatible(&cty, &ty) {
                    while self.consume(",") {
                        self.skip_assoc()?;
                    }
                    self.expect(")")?;
                    return Ok(e);
                }
            }
            if !self.consume(",") {
                break;
            }
        }
        self.expect(")")?;
        match default {
            Some(d) => Ok(d),
            None => Err(self.err("_Generic: no matching association and no default")),
        }
    }

    fn skip_assoc(&mut self) -> Result<(), String> {
        if self.peek().is_ident() && self.peek().text == "default" {
            self.next();
            self.expect(":")?;
            let _ = self.assign_expr()?;
        } else {
            let mut attr = DeclAttr::default();
            let mut ty = self.declspec(&mut attr)?;
            while self.consume("*") {
                ty = Ty::Ptr(Box::new(ty));
            }
            if self.at("[") {
                ty = self.type_suffix(ty)?;
            }
            self.expect(":")?;
            let _ = self.assign_expr()?;
        }
        Ok(())
    }

    fn stmt_keyword(&self) -> bool {
        matches!(
            self.peek().text.as_str(),
            "return" | "if" | "while" | "do" | "for" | "switch" | "case" | "default"
                | "break" | "continue" | "goto"
        )
    }

    fn const_expr(&mut self) -> Result<i64, String> {
        let n = self.conditional()?;
        match const_eval(&n) {
            Some(v) => Ok(v),
            None => Err(self.err("expected a constant expression")),
        }
    }

    fn is_constant(&self, e: &Node) -> bool {
        matches!(e.kind, NodeKind::Num(_) | NodeKind::Float(_) | NodeKind::Str(_))
    }

    fn parse_builtin(&mut self, bi: &str) -> Result<Node, String> {
        self.expect("(")?;
        match bi {
            "__builtin_unreachable" => {
                self.expect(")")?;
                Ok(Node {
                    kind: NodeKind::Unreachable,
                    ty: Ty::Void,
                })
            }
            "__builtin_expect" => {
                let c = self.assign_expr()?;
                if self.consume(",") {
                    let _ = self.assign_expr()?;
                }
                self.expect(")")?;
                Ok(c)
            }
            "__builtin_constant_p" => {
                let e = self.assign_expr()?;
                self.expect(")")?;
                Ok(self.num(if self.is_constant(&e) { 1 } else { 0 }, Ty::Int))
            }
            "__builtin_choose_expr" => {
                let c = self.assign_expr()?;
                self.consume(",");
                let a = self.assign_expr()?;
                self.consume(",");
                let b = self.assign_expr()?;
                self.expect(")")?;
                let pick = match const_eval(&c) {
                    Some(v) => v != 0,
                    None => true,
                };
                Ok(if pick { a } else { b })
            }
            "__builtin_types_compatible_p" => {
                let mut a1 = DeclAttr::default();
                let ta = self.declspec(&mut a1)?;
                self.consume(",");
                let mut a2 = DeclAttr::default();
                let tb = self.declspec(&mut a2)?;
                self.expect(")")?;
                Ok(self.num(if ty_compatible(&ta, &tb) { 1 } else { 0 }, Ty::Int))
            }
            "__builtin_offsetof" => {
                let mut a1 = DeclAttr::default();
                let ty = self.declspec(&mut a1)?;
                self.consume(",");
                let mut off = 0i64;
                let mut cur = ty.clone();
                loop {
                    if !self.peek().is_ident() {
                        break;
                    }
                    let name = self.next().text;
                    let def = match &cur {
                        Ty::Struct(s) | Ty::Union(s) => s.clone(),
                        _ => break,
                    };
                    if let Some(m) = def.members.borrow().iter().find(|m| m.name == name) {
                        off += m.offset as i64;
                        cur = m.ty.clone();
                    } else {
                        break;
                    }
                    if !self.consume(".") {
                        break;
                    }
                }
                self.expect(")")?;
                Ok(self.num(off, Ty::Unsigned(Box::new(Ty::Long))))
            }
            "__builtin_memcpy" | "__builtin_memset" | "__builtin_memmove" | "__builtin_memcmp" => {
                let mut args = Vec::new();
                if !self.consume(")") {
                    loop {
                        args.push(self.assign_expr()?);
                        if !self.consume(",") {
                            break;
                        }
                    }
                    self.expect(")")?;
                }
                let rt = match bi {
                    "__builtin_memcmp" => "memcmp",
                    "__builtin_memmove" => "memmove",
                    "__builtin_memset" => "memset",
                    _ => "memcpy",
                };
                let ret = if rt == "memcmp" {
                    Ty::Int
                } else {
                    Ty::Ptr(Box::new(Ty::Char))
                };
                Ok(Node {
                    kind: NodeKind::Call {
                        name: rt.to_string(),
                        args,
                        ret: ret.clone(),
                        variadic: false,
                    },
                    ty: ret,
                })
            }
            "__builtin_popcount" | "__builtin_popcountl" | "__builtin_popcountll" => {
                let e = self.assign_expr()?;
                self.expect(")")?;
                match const_eval(&e).map(|x| x as u64) {
                    Some(v) => Ok(self.num(v.count_ones() as i64, Ty::Int)),
                    None => Ok(Node {
                        kind: NodeKind::Call {
                            name: "__rcc_popcount".to_string(),
                            args: vec![e],
                            ret: Ty::Int,
                            variadic: false,
                        },
                        ty: Ty::Int,
                    }),
                }
            }
            "__builtin_bswap16" => {
                let e = self.assign_expr()?;
                self.expect(")")?;
                match const_eval(&e) {
                    Some(v) => Ok(self.num((v as u16).swap_bytes() as i64, Ty::Int)),
                    None => Ok(self.bswap_node(e, 2)),
                }
            }
            "__builtin_bswap32" => {
                let e = self.assign_expr()?;
                self.expect(")")?;
                match const_eval(&e) {
                    Some(v) => Ok(self.num((v as u32).swap_bytes() as i64, Ty::Unsigned(Box::new(Ty::Long)))),
                    None => Ok(self.bswap_node(e, 4)),
                }
            }
            "__builtin_bswap64" => {
                let e = self.assign_expr()?;
                self.expect(")")?;
                // 32-bit ABIs have no 64-bit scalar accumulator in the AST/codegen
                // model; a two-halfword reversal would still have nowhere to land.
                // Refuse explicitly instead of silently truncating to 32 bits.
                if matches!(self.abi, Abi::I386 | Abi::Arm7 | Abi::Win32) {
                    return Err(self.err("bswap64 not supported on this target: 32-bit ABI has no 64-bit scalar accumulator"));
                }
                match const_eval(&e) {
                    Some(v) => Ok(self.num((v as u64).swap_bytes() as i64, Ty::Unsigned(Box::new(Ty::Long)))),
                    None => Ok(self.bswap_node(e, 8)),
                }
            }
            "__memory_barrier" => {
                // Compiler barrier: prevents compiler reordering and emits no machine instruction;
                // rcc has no asm codegen, so evaluate directly as a no-op (no operands, discard the return value).
                self.expect(")")?;
                Ok(self.num(0, Ty::Int))
            }
            _ => Err(self.err("unsupported __builtin")),
        }
    }
}

/// Whether two types are compatible (the loose test for __builtin_types_compatible_p: category + width match)
fn ty_compatible(a: &Ty, b: &Ty) -> bool {
    match (a, b) {
        (Ty::Ptr(x), Ty::Ptr(y)) => ty_compatible(x, y),
        (Ty::Unsigned(x), Ty::Unsigned(y)) => ty_compatible(x, y),
        (Ty::Array(x, n), Ty::Array(y, m)) => n == m && ty_compatible(x, y),
        (Ty::Struct(x), Ty::Struct(y)) => Rc::ptr_eq(x, y),
        (Ty::Union(x), Ty::Union(y)) => Rc::ptr_eq(x, y),
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// The "called" function type of n's type: Func or Ptr(Func)
fn callee_func_ty(ty: &Ty) -> Option<Rc<FuncTy>> {
    match ty {
        Ty::Func(f) => Some(f.clone()),
        Ty::Ptr(inner) => match &**inner {
            Ty::Func(f) => Some(f.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn is_lvalue(n: &Node) -> bool {
    matches!(
        n.kind,
        NodeKind::Local(_) | NodeKind::Global(_) | NodeKind::Deref(_) | NodeKind::Member { .. }
    )
}
fn is_qualifier_keyword(t: &str) -> bool {
    matches!(t, "const" | "volatile" | "restrict" | "_Atomic" | "__const__" | "__volatile__" | "__restrict__")
}

fn is_decl_keyword(t: &str) -> bool {
    matches!(
        t,
        "int"
            | "char"
            | "short"
            | "long"
            | "unsigned"
            | "signed"
            | "__signed__"
            | "void"
            | "float"
            | "double"
            | "_Bool"
            | "struct"
            | "union"
            | "enum"
            | "typedef"
            | "static"
            | "extern"
            | "inline"
            | "register"
            | "__inline__"
            | "__inline"
            | "__extension__"
    )
}

fn is_annotation_macro(t: &str) -> bool {
    matches!(
        t,
        "__printf"
            | "__scanf"
            | "__format"
            | "__format_arg"
            | "__nonnull"
            | "__cold"
            | "__hot"
            | "__malloc"
            | "__deprecated"
            | "__always_inline"
            | "__noinline"
            | "__pure"
            | "__artificial"
            | "__assume_aligned"
            | "__maybe_unused"
            | "__visible"
            | "__weak"
            | "__packed"
            | "__aligned"
            | "__noclone"
            | "__nonull"
            | "__warn_unused_result"
            | "__used"
            | "__unused"
            | "__noreturn"
            | "__wur"
    )
}
