use std::sync::atomic::{AtomicUsize, Ordering};
// Type system: C's types are represented with Rust enums.
// Structs/unions are shared via Rc to avoid deep copies; comparison uses pointer equality.

use std::cell::RefCell;
use std::rc::Rc;

/// Calling convention
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Abi {
    /// System V AMD64: Linux / macOS / BSD
    SysV,
    /// Microsoft x64: Windows
    Win64,
    /// AArch64 AAPCS64: Linux / Android (Termux)
    A64,
    /// x86-64 macOS (Mach-O, System V argument passing)
    Darwin,
    /// arm64 macOS (Mach-O, AAPCS64 argument passing)
    DarwinA64,
    /// 32-bit x86 (cdecl: all arguments go on the stack)
    I386,
    /// 32-bit ARMv7 AAPCS hard float (VFP): Linux EABI
    Arm7,
    /// 32-bit Windows (PE32): cdecl stack argument passing same as I386, runtime goes through the kernel32 IAT
    Win32,
}

impl Abi {
    /// Number of register-passed arguments
    pub fn reg_args(&self) -> usize {
        match self {
            Abi::SysV => 6,
            Abi::Win64 => 4,
            Abi::A64 => 8,
            Abi::Darwin => 6,
            Abi::DarwinA64 => 8,
            Abi::Arm7 => 4,
            Abi::I386 | Abi::Win32 => 0,
        }
    }
    /// Shadow space size in bytes
    /// Win64's prologue additionally pushes rdi/rsi (2 of the 8x3), so the stack-argument base must shift accordingly
    /// Offset of the i-th argument on the stack (relative to the frame pointer); on i386 cdecl everything goes on the stack with 4-byte slots
    pub fn stack_arg_off(&self, i: usize) -> i64 {
        match self {
            Abi::SysV | Abi::Darwin => 16 + ((i - 6) as i64) * 8,
            // Win64: 16 (return address + saved rbp) + 16 (half the shadow space) + 32 (extra rdi/rsi saves)
            Abi::Win64 => 64 + ((i - 4) as i64) * 8,
            Abi::A64 | Abi::DarwinA64 => 16 + ((i - 8) as i64) * 8,
            Abi::Arm7 => 8 + ((i - 4) as i64) * 4,
            Abi::I386 | Abi::Win32 => 8 + (i as i64) * 4,
        }
    }

    /// Bytes of registers additionally pushed and saved in the prologue (Win64's rdi/rsi)
    pub fn reg_save_bytes(&self) -> usize {
        match self {
            Abi::SysV => 0,
            Abi::Win64 => 16,
            Abi::A64 => 0,
            Abi::Darwin => 0,
            Abi::DarwinA64 => 0,
            Abi::Arm7 => 0,
            Abi::I386 | Abi::Win32 => 0,
        }
    }

    /// Offset of the k-th "stack-placed" argument relative to the frame pointer
    pub fn stack_arg_off_k(&self, k: usize) -> i64 {
        match self {
            Abi::SysV | Abi::Darwin => 16 + (k as i64) * 8,
            Abi::Win64 => 48 + (k as i64) * 8,
            Abi::A64 | Abi::DarwinA64 => 16 + (k as i64) * 8,
            Abi::Arm7 | Abi::I386 | Abi::Win32 => 8 + (k as i64) * 4,
        }
    }

    /// Number of floating-point registers (SysV/AArch64 8, Win64 4, i386 none)
    pub fn fp_args(&self) -> usize {
        match self {
            Abi::Win64 => 4,
            Abi::I386 | Abi::Win32 => 0,
            _ => 8,
        }
    }

    pub fn shadow(&self) -> usize {
        match self {
            Abi::SysV => 0,
            Abi::Win64 => 32,
            Abi::A64 => 0,
            Abi::Darwin => 0,
            Abi::DarwinA64 => 0,
            Abi::Arm7 => 0,
            Abi::I386 | Abi::Win32 => 0,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Ty {
    Void,
    Char,
    Short,
    Int,
    Long,
    Ptr(Box<Ty>),
    Array(Box<Ty>, usize),
    Struct(Rc<StructDef>),
    Union(Rc<StructDef>),
    Func(Rc<FuncTy>),
    /// Double-precision floating point (float is also treated as double)
    Double,
    /// 80-bit x87 extended precision (long double on x86-64 System V).
    /// Stored as 16 bytes with 16-byte alignment; values live in memory and
    /// only reach the x87 stack while an operation is running.
    LongDouble,
    /// Signed 128-bit integer (__int128 / __int128_t), two 64-bit halves.
    Int128,
    /// Unsigned 128-bit integer (unsigned __int128 / __uint128_t).
    Unsigned128,
    /// Signed N-bit integer (`_BitInt(N)`). Storage is rounded up to 1/2/4/8/16
    /// bytes; arithmetic is truncated to N bits. `unsigned _BitInt(N)` wraps
    /// this in `Unsigned`, like every other integer type.
    BitInt(u32),
    /// Unsigned integer: the inner type is always Char / Short / Int / Long.
    /// Only affects zero-extension, logical shift right, unsigned div/mod and unsigned comparison; the width is unchanged.
    Unsigned(Box<Ty>),
}

/// Storage width in bytes of `_BitInt(N)` (rounded up to the next power of two).
pub fn bitint_storage(n: u32) -> usize {
    match n {
        1..=8 => 1,
        9..=16 => 2,
        17..=32 => 4,
        33..=64 => 8,
        _ => 16,
    }
}

#[derive(Clone, Debug)]
pub struct Member {
    pub name: String,
    pub ty: Ty,
    pub offset: usize,
}

#[derive(Clone, Debug)]
pub struct StructDef {
    pub tag: String,
    // Members / size / align / live in RefCell so a forward-declared transient
    // Rc can be filled in place when the complete definition arrives; every
    // holder of the transient Rc then sees the completed members.
    pub members: RefCell<Vec<Member>>,
    pub size: RefCell<usize>,
    pub align: RefCell<usize>,
    pub is_union: bool,
    pub complete: RefCell<bool>,
}

#[derive(Clone, Debug)]
pub struct FuncTy {
    pub ret: Ty,
    pub params: Vec<Ty>,
    pub names: Vec<String>,
    pub variadic: bool,
    /// true when declared with an explicit `(void)` parameter list.
    pub void_sig: bool,
}

impl PartialEq for Ty {
    fn eq(&self, other: &Ty) -> bool {
        match (self, other) {
            (Ty::Void, Ty::Void) => true,
            (Ty::Char, Ty::Char) => true,
            (Ty::Short, Ty::Short) => true,
            (Ty::Int, Ty::Int) => true,
            (Ty::Long, Ty::Long) => true,
            (Ty::Unsigned(a), Ty::Unsigned(b)) => a == b,
            (Ty::Int128, Ty::Int128) => true,
            (Ty::Unsigned128, Ty::Unsigned128) => true,
            (Ty::Int128, Ty::Unsigned128) | (Ty::Unsigned128, Ty::Int128) => true,
            (Ty::BitInt(a), Ty::BitInt(b)) => a == b,
            // unsigned and the same-width signed type agree on width, so they may be mutually assigned / passed
            (Ty::Unsigned(a), b) | (b, Ty::Unsigned(a)) => {
                size_of(a) == size_of(b) && b.is_integer()
            }
            (Ty::Ptr(a), Ty::Ptr(b)) => a == b,
            (Ty::Array(a, n), Ty::Array(b, m)) => a == b && n == m,
            // Structs are compared by identity to avoid infinite recursion on self-referential types
            (Ty::Struct(a), Ty::Struct(b)) => Rc::ptr_eq(a, b),
            (Ty::Union(a), Ty::Union(b)) => Rc::ptr_eq(a, b),
            (Ty::Func(a), Ty::Func(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

pub fn align_to(n: usize, a: usize) -> usize {
    if a <= 1 {
        n
    } else {
        (n + a - 1) / a * a
    }
}

/// Pointer width of the target data model (x86-64 / aarch64 = 8, i386 = 4).
/// The parser goes through here uniformly when computing struct layout and stack slots; switching targets only changes this one switch.
static PTR_SIZE: AtomicUsize = AtomicUsize::new(8);

pub fn set_ptr_size(n: usize) {
    PTR_SIZE.store(n, Ordering::Relaxed);
}

pub fn ptr_size() -> usize {
    PTR_SIZE.load(Ordering::Relaxed)
}

/// Encode a double as the 80-bit x87 extended form used by `long double` on
/// x86-64 System V: an 8-byte mantissa with an explicit integer bit, then a
/// 2-byte sign/exponent word, zero filled to the 16-byte object size.
pub fn f64_to_x87(v: f64) -> [u8; 16] {
    let bits = v.to_bits();
    let sign = (bits >> 63) & 1;
    let mut exp = ((bits >> 52) & 0x7ff) as i64;
    let mut frac = bits & 0x000f_ffff_ffff_ffff;
    let mut mant: u64;
    if exp == 0x7ff {
        // Infinity or NaN: an explicit integer bit marks both, and the quiet
        // bit is set so the value stays a NaN.
        exp = 0x7fff;
        mant = if frac == 0 {
            0x8000_0000_0000_0000
        } else {
            0xc000_0000_0000_0000 | (frac << 11)
        };
    } else if exp == 0 {
        if frac == 0 {
            exp = 0;
            mant = 0;
        } else {
            // Subnormal double: normalize it into the x87 range.
            let mut e = -1022i64;
            while frac & 0x0010_0000_0000_0000 == 0 {
                frac <<= 1;
                e -= 1;
            }
            frac &= 0x000f_ffff_ffff_ffff;
            exp = e + 16383;
            mant = 0x8000_0000_0000_0000 | (frac << 11);
        }
    } else {
        exp = exp - 1023 + 16383;
        mant = 0x8000_0000_0000_0000 | (frac << 11);
    }
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&mant.to_le_bytes());
    let se = ((sign as u16) << 15) | (exp as u16 & 0x7fff);
    out[8..10].copy_from_slice(&se.to_le_bytes());
    out
}

pub fn size_of(t: &Ty) -> usize {
    match t {
        Ty::Void => 1,
        Ty::Char => 1,
        Ty::Short => 2,
        Ty::Int => 4,
        Ty::Long => ptr_size(),
        Ty::Ptr(_) => ptr_size(),
        Ty::Array(e, n) => size_of(e) * n,
        Ty::Struct(s) | Ty::Union(s) => *s.size.borrow(),
        Ty::Func(_) => ptr_size(),
        Ty::Double => 8,
        Ty::LongDouble => 16,
        Ty::Int128 | Ty::Unsigned128 => 16,
        Ty::BitInt(n) => bitint_storage(*n),
        Ty::Unsigned(t) => size_of(t),
    }
}

pub fn align_of(t: &Ty) -> usize {
    match t {
        Ty::Array(e, _) => align_of(e),
        Ty::Struct(s) | Ty::Union(s) => s.align.borrow().max(1),
        Ty::Void => 1,
        Ty::Char => 1,
        Ty::Short => 2,
        Ty::Int => 4,
        Ty::Double => 8,
        Ty::LongDouble => 16,
        Ty::Int128 | Ty::Unsigned128 => 16,
        Ty::BitInt(n) => bitint_storage(*n),
        Ty::Unsigned(t) => align_of(t),
        _ => ptr_size(),
    }
}

impl Ty {
    pub fn is_integer(&self) -> bool {
        matches!(self, Ty::Char | Ty::Short | Ty::Int | Ty::Long | Ty::Int128 | Ty::Unsigned128 | Ty::BitInt(_) | Ty::Unsigned(_))
    }
    /// The bit width for `_BitInt(N)` / `unsigned _BitInt(N)`, else None.
    pub fn bitint_width(&self) -> Option<u32> {
        match self {
            Ty::BitInt(n) => Some(*n),
            Ty::Unsigned(t) => match &**t {
                Ty::BitInt(n) => Some(*n),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn is_int128(&self) -> bool {
        matches!(self, Ty::Int128 | Ty::Unsigned128)
    }
    pub fn is_unsigned(&self) -> bool {
        matches!(self, Ty::Unsigned(_) | Ty::Unsigned128)
    }
    /// Strip the unsigned wrapper to get the same-width signed type
    pub fn signed_of(&self) -> Ty {
        match self {
            Ty::Unsigned(t) => (**t).clone(),
            Ty::Unsigned128 => Ty::Int128,
            other => other.clone(),
        }
    }
    pub fn is_ptr(&self) -> bool {
        matches!(self, Ty::Ptr(_))
    }
    pub fn is_float(&self) -> bool {
        matches!(self, Ty::Double)
    }
    /// 80-bit x87 `long double`; kept apart from `is_float` because the value
    /// model is memory based rather than an xmm register.
    pub fn is_long_double(&self) -> bool {
        matches!(self, Ty::LongDouble)
    }
    pub fn is_arith(&self) -> bool {
        self.is_integer() || self.is_float() || self.is_long_double()
    }
    pub fn is_array(&self) -> bool {
        matches!(self, Ty::Array(..))
    }
    pub fn is_aggregate(&self) -> bool {
        matches!(self, Ty::Struct(_) | Ty::Union(_))
    }
    /// Types whose expression value is the address of the object rather than a
    /// register: structures, unions and 80-bit `long double`. Arguments and
    /// return values of these travel through a pointer in %rax.
    pub fn is_byref(&self) -> bool {
        self.is_aggregate() || self.is_long_double()
    }
    pub fn is_scalar(&self) -> bool {
        self.is_integer() || self.is_ptr()
    }
    /// Get the element type of a pointer/array
    pub fn pointee(&self) -> Ty {
        match self {
            Ty::Ptr(b) => (**b).clone(),
            Ty::Array(b, _) => (**b).clone(),
            _ => Ty::Int,
        }
    }
    /// Arrays and functions decay to pointers in expressions
    pub fn decay(&self) -> Ty {
        match self {
            Ty::Array(b, _) => Ty::Ptr(b.clone()),
            Ty::Func(f) => Ty::Ptr(Box::new(Ty::Func(f.clone()))),
            _ => self.clone(),
        }
    }
    pub fn describe(&self) -> String {
        match self {
            Ty::Void => "void".into(),
            Ty::Char => "char".into(),
            Ty::Short => "short".into(),
            Ty::Int => "int".into(),
            Ty::Long => "long".into(),
            Ty::Ptr(b) => format!("{}*", b.describe()),
            Ty::Array(b, n) => format!("{}[{}]", b.describe(), n),
            Ty::Struct(s) => format!("struct {}", s.tag),
            Ty::Union(s) => format!("union {}", s.tag),
            Ty::Func(f) => format!("{}()", f.ret.describe()),
            Ty::Double => "double".into(),
            Ty::LongDouble => "long double".into(),
            Ty::Int128 => "__int128".into(),
            Ty::Unsigned128 => "unsigned __int128".into(),
            Ty::BitInt(n) => format!("_BitInt({})", n),
            Ty::Unsigned(t) => format!("unsigned {}", t.describe()),
        }
    }
}
/// Argument landing spot: integer register / floating-point register / stack
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArgLoc {
    Gp(usize),
    Fp(usize),
    Stack(usize),
}

/// Decide the landing spot of each argument/parameter according to the ABI.
/// SysV and AAPCS64 use separate counters for integers and floats; Win64 allocates by "position".
pub fn plan_args(abi: Abi, tys: &[Ty], ld_mem: bool) -> Vec<ArgLoc> {
    let mut out = Vec::with_capacity(tys.len());
    let (mut gp, mut fp, mut stk) = (0usize, 0usize, 0usize);
    let gp_max = abi.reg_args();
    let fp_max = abi.fp_args();
    for t in tys.iter() {
        let is_f = t.is_float();
        // A variadic `long double` travels by value in two consecutive stack
        // slots, the MEMORY class the platform ABI defines, so a system printf
        // reads the 80-bit value where it expects it.
        if ld_mem && t.is_long_double() {
            out.push(ArgLoc::Stack(stk));
            out.push(ArgLoc::Stack(stk + 1));
            stk += 2;
            continue;
        }
        // A 128-bit value travels as two consecutive 64-bit stack slots
        // (low half then high half); the register pair ABI is not wired.
        if t.is_int128() {
            out.push(ArgLoc::Stack(stk));
            out.push(ArgLoc::Stack(stk + 1));
            stk += 2;
            continue;
        }
        let loc = match abi {
            Abi::I386 | Abi::Win32 => {
                // cdecl: doubles take two 4-byte slots, everything else one
                let k = stk;
                stk += if is_f { 2 } else { 1 };
                ArgLoc::Stack(k)
            }
            Abi::Win64 => {
                if out.len() < 4 {
                    if is_f {
                        ArgLoc::Fp(out.len())
                    } else {
                        ArgLoc::Gp(out.len())
                    }
                } else {
                    let k = stk;
                    stk += 1;
                    ArgLoc::Stack(k)
                }
            }
            _ => {
                if is_f {
                    if fp < fp_max {
                        let k = fp;
                        fp += 1;
                        ArgLoc::Fp(k)
                    } else {
                        let k = stk;
                        stk += 1;
                        ArgLoc::Stack(k)
                    }
                } else if gp < gp_max {
                    let k = gp;
                    gp += 1;
                    ArgLoc::Gp(k)
                } else {
                    let k = stk;
                    stk += 1;
                    ArgLoc::Stack(k)
                }
            }
        };
        out.push(loc);
    }
    out
}
