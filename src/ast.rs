// Intermediate representation: AST nodes, statements, functions, global variables, initialization data

use crate::types::Ty;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnOp {
    Neg,
    Not,
    BitNot,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub kind: NodeKind,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub enum NodeKind {
    Num(i64),
    /// Floating-point literal
    Float(f64),
    /// String literal: a label already registered into .rodata
    Str(String),
    /// Local variable (address = rbp + offset)
    Local(i64),
    /// Global variable/function name (taking its address is wrapped in an Addr)
    Global(String),
    /// Take a function address (the pointer value a function name decays into)
    FuncAddr(String),
    /// Indirect call: callee evaluates to a function address
    CallInd {
        callee: Box<Node>,
        args: Vec<Node>,
        ret: Ty,
        variadic: bool,
    },
    Call {
        name: String,
        args: Vec<Node>,
        ret: Ty,
        variadic: bool,
    },
    Assign {
        lhs: Box<Node>,
        rhs: Box<Node>,
    },
    Bin {
        op: BinOp,
        lhs: Box<Node>,
        rhs: Box<Node>,
    },
    Un {
        op: UnOp,
        e: Box<Node>,
    },
    Cast(Box<Node>),
    Cond {
        c: Box<Node>,
        a: Box<Node>,
        b: Box<Node>,
    },
    Comma(Box<Node>, Box<Node>),
    /// GNU statement expression `({ ... })`: execute body first, the result is the last expression statement
    StmtExpr {
        body: Vec<Stmt>,
        result: Option<Box<Node>>,
    },
    Member {
        base: Box<Node>,
        offset: i64,
    },
    Deref(Box<Node>),
    Addr(Box<Node>),
    IncDec {
        e: Box<Node>,
        inc: bool,
        prefix: bool,
    },
    LogAnd(Box<Node>, Box<Node>),
    LogOr(Box<Node>, Box<Node>),
    /// `__builtin_unreachable()`: marks a statement as terminating control
    /// flow; reaching it is undefined behaviour. Emitted as a trap.
    Unreachable,
}

#[derive(Clone, Debug)]
pub struct AsmOperand {
    pub constraint: String,
    pub expr: Option<Node>,
}

#[derive(Clone, Debug)]
pub struct AsmStmt {
    pub template: String,
    pub outputs: Vec<AsmOperand>,
    pub inputs: Vec<AsmOperand>,
    pub clobbers: Vec<String>,
    pub volatile: bool,
    /// True when this asm template is not supported by the codegen;
    /// the warning is deferred to codegen time for an actually emitted function.
    pub unsupported: bool,
    /// True for `asm goto` (label outputs are not bound).
    pub is_goto: bool,
    /// True for an ALTERNATIVE patch template (kernel .altinstructions block);
    /// not bound, the fallback resolves to the runtime __sw_hweight helpers.
    pub alt: bool,
}

#[derive(Clone, Debug)]
pub enum Stmt {
    Expr(Node),
    Asm(AsmStmt),
    Return(Option<Node>),
    If {
        c: Node,
        t: Box<Stmt>,
        e: Option<Box<Stmt>>,
    },
    While {
        c: Node,
        body: Box<Stmt>,
    },
    DoWhile {
        body: Box<Stmt>,
        c: Node,
    },
    For {
        init: Option<Box<Stmt>>,
        cond: Option<Node>,
        inc: Option<Node>,
        body: Box<Stmt>,
    },
    Block(Vec<Stmt>),
    Break,
    Continue,
    Switch {
        c: Node,
        cases: Vec<(i64, usize)>,
        default: Option<usize>,
        body: Box<Stmt>,
    },
    Case(usize),
    Label(String),
    Goto(String),
    Null,
}

#[derive(Clone, Debug)]
pub enum InitItem {
    Bytes(Vec<u8>),
    Sym(String),
}

#[derive(Clone, Debug)]
pub struct GlobalInit {
    pub size: usize,
    pub items: Vec<(usize, InitItem)>,
}

#[derive(Clone, Debug)]
pub struct GlobalVar {
    pub name: String,
    pub ty: Ty,
    pub is_static: bool,
    pub is_extern: bool,
    /// `_Thread_local`: one copy per thread instead of one global copy.
    pub is_tls: bool,
    pub init: Option<GlobalInit>,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub ret: Ty,
    pub params: Vec<(i64, Ty)>,
    pub stack_size: i64,
    /// Frame slot that holds the hidden structure-return pointer (0 if the
    /// function does not return an aggregate)
    pub ret_slot: i64,
    pub body: Stmt,
    pub is_static: bool,
    pub is_inline: bool,
    pub variadic: bool,
    /// Frame slot of the SysV variadic register-save block (0 when the
    /// function is not variadic or the ABI does not need one)
    pub va_slot: i64,
    /// Frame slot holding the saved Win64 callee-saved argument registers
    /// (0 on the ABIs that push them in the prologue)
    pub saved_slot: i64,
    /// Source line of the opening `{` of the function body (1-based), used by
    /// `-g` to emit `.loc` directives. 0 = unknown.
    pub line: usize,
}

#[derive(Debug, Default)]
pub struct Program {
    pub globals: Vec<GlobalVar>,
    pub funcs: Vec<Function>,
    pub strings: Vec<(String, Vec<u8>)>,
    /// Compiler warnings collected during parsing (e.g. [[deprecated]] use).
    pub warnings: Vec<String>,
}
// ---------------------------------------------------------------------------
// Structure return helpers
//
// A call whose result type is a structure needs scratch memory for the value
// the callee writes through the hidden return pointer. The frame layout has to
// be known before the prologue is emitted, so the body is walked once, in
// exactly the same order code generation visits it, to collect the sizes.
// ---------------------------------------------------------------------------

fn walk_node(n: &Node, out: &mut Vec<usize>) {
    match &n.kind {
        NodeKind::Call { args, ret, .. } => {
            if ret.is_byref() {
                out.push(crate::types::size_of(ret));
            }
            for a in args {
                walk_node(a, out);
            }
        }
        NodeKind::CallInd { callee, args, ret, .. } => {
            if ret.is_byref() {
                out.push(crate::types::size_of(ret));
            }
            walk_node(callee, out);
            for a in args {
                walk_node(a, out);
            }
        }
        NodeKind::Assign { lhs, rhs } => {
            walk_node(lhs, out);
            walk_node(rhs, out);
        }
        NodeKind::Bin { lhs, rhs, .. } => {
            walk_node(lhs, out);
            walk_node(rhs, out);
        }
        NodeKind::Un { e, .. } | NodeKind::Cast(e) | NodeKind::Deref(e) | NodeKind::Addr(e) => {
            walk_node(e, out)
        }
        NodeKind::IncDec { e, .. } => walk_node(e, out),
        NodeKind::Cond { c, a, b } => {
            walk_node(c, out);
            walk_node(a, out);
            walk_node(b, out);
        }
        NodeKind::Comma(a, b) | NodeKind::LogAnd(a, b) | NodeKind::LogOr(a, b) => {
            walk_node(a, out);
            walk_node(b, out);
        }
        NodeKind::Member { base, .. } => walk_node(base, out),
        NodeKind::StmtExpr { body, result } => {
            for st in body {
                walk_stmt_sret(st, out);
            }
            if let Some(r) = result {
                walk_node(r, out);
            }
        }
        _ => {}
    }
}

pub fn walk_stmt_sret(s: &Stmt, out: &mut Vec<usize>) {
    match s {
        Stmt::Expr(e) => walk_node(e, out),
        Stmt::Asm(a) => {
            for op in a.outputs.iter().chain(a.inputs.iter()) {
                if let Some(e) = &op.expr {
                    walk_node(e, out);
                }
            }
        }
        Stmt::Return(Some(e)) => walk_node(e, out),
        Stmt::Return(None) | Stmt::Break | Stmt::Continue | Stmt::Null => {}
        Stmt::If { c, t, e } => {
            walk_node(c, out);
            walk_stmt_sret(t, out);
            if let Some(e) = e {
                walk_stmt_sret(e, out);
            }
        }
        Stmt::While { c, body } => {
            walk_node(c, out);
            walk_stmt_sret(body, out);
        }
        Stmt::DoWhile { body, c } => {
            walk_stmt_sret(body, out);
            walk_node(c, out);
        }
        Stmt::For { init, cond, inc, body } => {
            if let Some(i) = init {
                walk_stmt_sret(i, out);
            }
            if let Some(c) = cond {
                walk_node(c, out);
            }
            if let Some(i) = inc {
                walk_node(i, out);
            }
            walk_stmt_sret(body, out);
        }
        Stmt::Block(list) => {
            for st in list {
                walk_stmt_sret(st, out);
            }
        }
        Stmt::Switch { c, body, .. } => {
            walk_node(c, out);
            walk_stmt_sret(body, out);
        }
        Stmt::Case(_) | Stmt::Label(_) | Stmt::Goto(_) => {}
    }
}

/// Offsets (relative to the frame pointer) of the scratch slots that hold
/// structure return values, one per aggregate-returning call site.
pub fn sret_frame_slots(body: &Stmt, stack_size: i64) -> Vec<i64> {
    let mut sizes = Vec::new();
    walk_stmt_sret(body, &mut sizes);
    let mut base = stack_size as usize;
    let mut out = Vec::with_capacity(sizes.len());
    for sz in sizes {
        let sz = sz.max(1);
        base = crate::types::align_to(base, 8) + sz;
        out.push(-(base as i64));
    }
    out
}

/// True when the expression denotes a place whose address can be taken
pub fn is_lvalue_node(e: &Node) -> bool {
    matches!(
        e.kind,
        NodeKind::Local(_)
            | NodeKind::Global(_)
            | NodeKind::Str(_)
            | NodeKind::Member { .. }
            | NodeKind::Deref(_)
    )
}
