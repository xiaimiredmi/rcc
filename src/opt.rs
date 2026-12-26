// Assembly-level peephole optimization.
//
// The code generator is a naive tree walk that emits lots of `push %rax` /
// `pop %rdi` temporary moves, plus redundancies such as `add $0, %rsp` and
// `jmp` immediately followed by a label. Here we rewrite locally at the text
// level; every rule is single-instruction and provably equivalent, with no
// cross-basic-block analysis.

/// Split one instruction into (mnemonic, operand string)
fn split(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('.') || t.ends_with(':') || t.starts_with('#') {
        return None;
    }
    match t.find(char::is_whitespace) {
        Some(p) => Some((&t[..p], t[p..].trim())),
        None => Some((t, "")),
    }
}

fn is_imm(ops: &str) -> bool {
    ops.trim_start().starts_with('$')
}

fn imm_of(ops: &str) -> Option<i64> {
    let t = ops.trim();
    let r = t.strip_prefix('$')?;
    let r = r.split(',').next()?.trim();
    r.parse::<i64>().ok()
}

/// When `push %rX` is immediately followed by `pop %rY`, degenerate into a single register move
fn merge_push_pop(inp: &[String], out: &mut Vec<String>) -> usize {
    let a = match split(&inp[0]) {
        Some(("push", o)) => o,
        _ => return 0,
    };
    let b = match split(&inp[1]) {
        Some(("pop", o)) => o,
        _ => return 0,
    };
    if !a.starts_with('%') || !b.starts_with('%') {
        return 0;
    }
    if a == b {
        // push/pop of the same register: delete the whole pair
        return 2;
    }
    out.push(format!("  mov {}, {}", a, b));
    2
}

/// push %rax / mov(imm) %rax / pop %rdi
///   → mov %rax, %rdi / mov(imm) %rax
/// Frequent in constant stores; saves two memory round-trips.
fn const_store(inp: &[String], out: &mut Vec<String>) -> usize {
    if inp.len() < 3 {
        return 0;
    }
    let a = match split(&inp[0]) {
        Some(("push", o)) => o,
        _ => return 0,
    };
    let (m2, o2) = match split(&inp[1]) {
        Some(t) => t,
        None => return 0,
    };
    if m2 != "mov" && m2 != "movabs" {
        return 0;
    }
    let mut parts = o2.splitn(2, ',');
    let src = parts.next().unwrap_or("").trim();
    let dst = parts.next().unwrap_or("").trim();
    if !is_imm(src) || dst != a {
        return 0;
    }
    let (m3, o3) = match split(&inp[2]) {
        Some(t) => t,
        None => return 0,
    };
    if m3 != "pop" || !o3.starts_with('%') || o3 == a {
        return 0;
    }
    out.push(format!("  mov {}, {}", a, o3));
    out.push(format!("  {} {}, {}", m2, src, dst));
    3
}

/// Delete add/sub of 0 to the stack pointer
fn zero_adjust(line: &str) -> Option<()> {
    let (m, ops) = split(line)?;
    if m != "add" && m != "sub" {
        return None;
    }
    let mut it = ops.splitn(2, ',');
    let amount = imm_of(it.next()?)?;
    let dst = it.next()?.trim();
    if amount == 0 && dst == "%rsp" {
        return Some(());
    }
    None
}

/// jmp to the immediately following label: delete it
fn jump_to_next(line: &str, next: &str) -> bool {
    if let Some(("jmp", ops)) = split(line) {
        let target = ops.trim();
        if !target.is_empty() && next.trim() == format!("{}:", target) {
            return true;
        }
    }
    false
}

/// mov %rX, %rX (a no-op only for self-writes of 64-bit registers; writing a
/// 32-bit register zero-extends to 64 bits and cannot be deleted)
fn self_move(line: &str) -> bool {
    if let Some((m, ops)) = split(line) {
        if m != "mov" {
            return false;
        }
        let mut it = ops.splitn(2, ',');
        let a = it.next().unwrap_or("").trim();
        let b = it.next().unwrap_or("").trim();
        return !a.is_empty() && a == b && a.starts_with("%r");
    }
    false
}

/// For debugging: RCC_RULES="store,load,sink,const,pp" enables only the listed rules
fn enabled(name: &str) -> bool {
    match std::env::var("RCC_RULES") {
        Ok(v) => v.split(',').any(|x| x.trim() == name),
        Err(_) => true,
    }
}

/// One scan pass; returns how many instructions this round deleted/rewrote
fn pass(lines: &[String]) -> (Vec<String>, usize) {
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    let mut changed = 0;

    while i < lines.len() {
        let rest = &lines[i..];

        if (enabled("store") || enabled("cstore") || enabled("gstore")) && rest.len() >= 4 {
            let n = fold_local_store(lines, i, &mut out);
            if n > 0 {
                changed += 1;
                i += n;
                continue;
            }
        }
        if enabled("load") {
            let n = fold_lea_load(lines, i, &mut out);
            if n > 0 {
                changed += 1;
                i += n;
                continue;
            }
        }
        if enabled("imm") {
            let n = imm_arith(lines, i, &mut out);
            if n > 0 {
                changed += 1;
                i += n;
                continue;
            }
        }
        if enabled("sink") && rest.len() >= 3 {
            let n = sink_push_pop(lines, i, &mut out);
            if n > 0 {
                changed += 1;
                i += n;
                continue;
            }
            let n = const_store(rest, &mut out);
            if n > 0 {
                changed += 1;
                i += n;
                continue;
            }
        }
        if rest.len() >= 2 {
            let n = merge_push_pop(rest, &mut out);
            if n > 0 {
                changed += 1;
                i += n;
                continue;
            }
            if jump_to_next(&rest[0], &rest[1]) {
                changed += 1;
                i += 1;
                continue;
            }
        }
        if zero_adjust(&rest[0]).is_some() || self_move(&rest[0]) {
            changed += 1;
            i += 1;
            continue;
        }

        out.push(rest[0].clone());
        i += 1;
    }
    (out, changed)
}

/// Optimize a whole block of assembly; level 0 returns it unchanged. Returns
/// (optimized text, change in statement count)
pub fn peephole(src: &str, level: u8) -> (String, usize) {
    if level == 0 {
        return (src.to_string(), 0);
    }
    let lines: Vec<String> = src.lines().map(|s| s.to_string()).collect();
    let before = lines.len();
    let mut cur = lines;
    // Rules trigger each other (e.g. after merging a constant store, push/pop
    // become adjacent), so run to a fixed point
    let rounds = match std::env::var("RCC_OPT_ROUNDS") {
        Ok(v) => v.parse().unwrap_or(1),
        Err(_) => if level >= 2 { 8 } else { 3 },
    };
    for _ in 0..rounds {
        let (next, changed) = pass(&cur);
        cur = next;
        if changed == 0 {
            break;
        }
    }
    let after = cur.len();
    let mut s = cur.join("\n");
    if src.ends_with('\n') {
        s.push('\n');
    }
    (s, before - after)
}

/// Decide whether an instruction may change the stack pointer / produce control flow
fn is_plain(mn: &str) -> bool {
    matches!(
        mn,
        "mov" | "movabs" | "movzbl" | "movzwl" | "movsbl" | "movswl" | "movslq" | "lea"
            | "add" | "sub" | "imul" | "and" | "or" | "xor" | "cmp" | "test" | "neg" | "not"
            | "inc" | "dec" | "shl" | "shr" | "sar" | "movb" | "movw" | "movl" | "movq"
            | "imull" | "addl" | "subl" | "cmpl" | "andl" | "orl" | "xorl"
    )
}

/// Whether this instruction writes register reg (as the destination operand)
fn writes_reg(line: &str, reg: &str) -> bool {
    let (mn, ops) = match split(line) {
        Some(t) => t,
        None => return true, // label/pseudo-instruction: handle conservatively
    };
    if mn == "cmp" || mn == "test" {
        return false;
    }
    match mn {
        "neg" | "not" | "inc" | "dec" => ops.trim() == reg,
        _ => {
            let last = ops.rsplit(',').next().unwrap_or("").trim();
            last == reg
        }
    }
}

/// push %rax …(several instructions touching neither rsp nor rdi)… pop %rdi
///   → mov %rax, %rdi + those instructions
///
/// This is exactly the shape of a binary operation "push the left operand,
/// compute the right operand into rax, then fetch the left operand back".
/// Prefixing a single register copy avoids the stack entirely while keeping
/// the convention rdi=left / rax=right.
fn sink_push_pop(lines: &[String], i: usize, out: &mut Vec<String>) -> usize {
    let a = match split(&lines[i]) {
        Some(("push", o)) => o,
        _ => return 0,
    };
    if a != "%rax" {
        return 0;
    }
    if i > 0 && lines[i - 1].trim_end().ends_with(':') {
        return 0;
    }
    let mut k = i + 1;
    let limit = (i + 7).min(lines.len());
    while k < limit {
        let (mn, ops) = match split(&lines[k]) {
            Some(t) => t,
            None => return 0,
        };
        if mn == "pop" {
            if ops.trim() != "%rdi" {
                return 0;
            }
            out.push("  mov %rax, %rdi".to_string());
            for l in lines.iter().take(k).skip(i + 1) {
                out.push(l.clone());
            }
            return k - i + 1;
        }
        if !is_plain(mn) || ops.contains("%rsp") || ops.contains("%rdi") {
            return 0;
        }
        k += 1;
    }
    0
}

/// `lea D(%rbp), %rax` + `movX (%rax), %rax`  →  `movX D(%rbp), %rax`
/// Folding binary operations whose right operand is a constant:
///   push %rax / movabs $C,%rax / pop %rdi / add %rdi,%rax
///   → add $C, %rax
/// Such sequences are very common in expressions like n+1, i<10, p+2.
fn imm_arith(lines: &[String], i: usize, out: &mut Vec<String>) -> usize {
    if i + 3 >= lines.len() {
        return 0;
    }
    if !matches!(split(&lines[i]), Some(("push", "%rax"))) {
        return 0;
    }
    let (cm, co) = match split(&lines[i + 1]) {
        Some(t) => t,
        None => return 0,
    };
    if !(cm == "movabs" || cm == "mov") || !co.ends_with("%rax") {
        return 0;
    }
    let c = match imm_of(co) {
        Some(v) => v,
        None => return 0,
    };
    if !matches!(split(&lines[i + 2]), Some(("pop", "%rdi"))) {
        return 0;
    }
    let (m, o) = match split(&lines[i + 3]) {
        Some(t) => t,
        None => return 0,
    };
    let mut it = o.splitn(2, ',');
    let src = it.next().unwrap_or("").trim();
    let dst = it.next().unwrap_or("").trim();
    if src != "%rdi" {
        return 0;
    }

    // Only the form where the result lands in %rax can be folded directly, so
    // that %rax's semantics stay unchanged
    let commutative = matches!(m, "add" | "imul" | "and" | "or" | "xor");
    let ok = if commutative {
        dst == "%rax"
    } else if m == "cmp" || m == "sub" {
        // cmp's result lives only in the flags; a following setcc/jcc only reads the flags
        // sub is non-commutative: it holds only when %rax is the minuend
        dst == "%rax" || dst == "%rdi"
    } else {
        false
    };
    if !ok {
        return 0;
    }
    if m == "sub" && dst == "%rax" {
        // sub %rdi, %rax computes rax-rdi; with rax=C it becomes C-rdi, which cannot be folded
        return 0;
    }
    if (m == "cmp" || m == "sub") && dst == "%rdi" {
        // cmp %rdi,%rax computes rax-rdi; folding to $C,%rax requires dst==%rax
        if dst != "%rax" && m == "cmp" {
            // cmp %rax,%rdi → cmp $C,%rdi; it must be followed immediately by a flags-only instruction
            if i + 4 >= lines.len() {
                return 0;
            }
            let nxt = lines[i + 4].trim();
            let flags_only = nxt.starts_with("set") || nxt.starts_with("j") || nxt.starts_with("movzbl %al");
            if !flags_only {
                return 0;
            }
        }
    }

    // Immediate width: a 64-bit register target only accepts a sign-extended 32-bit immediate
    let wide = dst.starts_with("%r");
    if wide && !(c >= i32::MIN as i64 && c <= i32::MAX as i64) {
        return 0;
    }
    if wide && (m == "imul" && (c < i32::MIN as i64 || c > i32::MAX as i64)) {
        return 0;
    }

    // 32-bit target: the mnemonic needs the l suffix
    let mnem = if wide {
        m.to_string()
    } else {
        format!("{}l", m)
    };
    out.push(format!("  {} ${}, {}", mnem, c, dst));
    4
}

fn fold_lea_load(lines: &[String], i: usize, out: &mut Vec<String>) -> usize {
    if i + 1 >= lines.len() {
        return 0;
    }
    let (m0, o0) = match split(&lines[i]) {
        Some(t) => t,
        None => return 0,
    };
    if m0 != "lea" || !o0.ends_with("%rax") {
        return 0;
    }
    let disp = o0.split(',').next().unwrap_or("").trim();
    if !disp.ends_with("(%rbp)") {
        return 0;
    }
    let (m1, o1) = match split(&lines[i + 1]) {
        Some(t) => t,
        None => return 0,
    };
    if !matches!(m1, "mov" | "movb" | "movw" | "movl" | "movq" | "movslq" | "movzbl" | "movzwl" | "movsbl" | "movswl") {
        return 0;
    }
    if o1 != "(%rax), %rax" {
        return 0;
    }
    out.push(format!("  {} {}, %rax", m1, disp));
    2
}

/// Fold "take the local's address → push → compute the value → pop %rdi → write (%rdi)"
/// into a single instruction that writes the stack slot directly. This appears
/// in almost every assignment statement.
fn fold_local_store(lines: &[String], i: usize, out: &mut Vec<String>) -> usize {
    let (m0, o0) = match split(&lines[i]) {
        Some(t) => t,
        None => return 0,
    };
    if m0 != "lea" || !o0.ends_with("%rax") {
        return 0;
    }
    let disp = o0.split(',').next().unwrap_or("").trim().to_string();
    if !disp.ends_with("(%rbp)") {
        return 0;
    }
    if i + 2 >= lines.len() {
        return 0;
    }
    match split(&lines[i + 1]) {
        Some(("push", "%rax")) => {}
        _ => return 0,
    }

    // Find pop %rdi; the stack must not be touched in between
    let mut k = i + 2;
    let limit = (i + 9).min(lines.len());
    while k < limit {
        match split(&lines[k]) {
            Some(("pop", "%rdi")) => break,
            Some((mn, ops)) => {
                if !is_plain(mn) || ops.contains("%rsp") {
                    return 0;
                }
            }
            None => return 0,
        }
        k += 1;
    }
    if k >= limit || k + 1 >= lines.len() {
        return 0;
    }
    // The trailing memory write: mov %X, (%rdi)
    let (sm, so) = match split(&lines[k + 1]) {
        Some(t) => t,
        None => return 0,
    };
    if !matches!(sm, "mov" | "movb" | "movw" | "movl" | "movq") {
        return 0;
    }
    let mut it = so.splitn(2, ',');
    let src = it.next().unwrap_or("").trim();
    let dst = it.next().unwrap_or("").trim();
    if dst != "(%rdi)" || !matches!(src, "%al" | "%ax" | "%eax" | "%rax") {
        return 0;
    }
    // A 128-bit value stores two halves: low half here, high half as
    // `mov %rdx, 8(%rdi)`. Folding only the low half would leave the high
    // half writing through a stale %rdi, so keep the paired sequence intact.
    if k + 2 < lines.len() {
        if let Some((m2, o2)) = split(&lines[k + 2]) {
            if m2 == "mov"
                && o2
                    .splitn(2, ',')
                    .nth(1)
                    .map(|d| d.trim() == "8(%rdi)")
                    .unwrap_or(false)
            {
                return 0;
            }
        }
    }

    let body = &lines[i + 2..k];
    // Constant direct store: movabs $C, %rax → movl $C, D(%rbp)
    if enabled("cstore") && body.len() == 1 {
        if let Some((bm, bo)) = split(&body[0]) {
            if (bm == "movabs" || bm == "mov") && bo.ends_with("%rax") && is_imm(bo) {
                let imm = bo.split(',').next().unwrap_or("").trim();
                // The store width is determined by the source register:
                // mov %rax,(%rdi) is an 8-byte write. If we guessed 4 bytes from
                // the mnemonic "mov", the high half of the pointer would keep garbage.
                let width = match src {
                    "%al" => 1,
                    "%ax" => 2,
                    "%eax" => 4,
                    _ => 8,
                };
                let store_mn = match width {
                    1 => "movb",
                    2 => "movw",
                    4 => "movl",
                    _ => "movq",
                };
                // A movq immediate to memory can only be a sign-extended 32-bit value; give up when out of range
                if width == 8 {
                    match imm_of(&format!("{}, %rax", imm)) {
                        Some(v) if v >= i32::MIN as i64 && v <= i32::MAX as i64 => {}
                        _ => return 0,
                    }
                }
                out.push(format!("  {} {}, {}", store_mn, imm, disp));
                return k - i + 2;
            }
        }
    }
    if body.is_empty() || !enabled("gstore") {
        return 0;
    }
    // The body may access memory indirectly through %rax / %rdi (e.g. x = x + 1
    // first takes the address with lea and then does movslq (%rax)). After deleting
    // the lea, %rax no longer holds that address, so such bodies are never folded.
    for l in body {
        if l.contains("(%rax)") || l.contains("%rdi") {
            return 0;
        }
    }
    if std::env::var("RCC_OPT_TRACE").is_ok() {
        eprintln!("[store] {} -> {} {{", disp, src);
        for l in &lines[i..=k + 1] {
            eprintln!("      {}", l.trim());
        }
        eprintln!("}}");
    }
    for l in body {
        out.push(l.clone());
    }
    let gmn = match src {
        "%al" => "movb",
        "%ax" => "movw",
        "%eax" => "movl",
        _ => "movq",
    };
    out.push(format!("  {} {}, {}", gmn, src, disp));
    k - i + 2
}
