//! XYZ: a language that mixes C, Rust, C++, Python, Java, Go and R surface
//! syntax, compiled by rcc's own front end.
//!
//! Pipeline: the XYZ front end reads the source, lowers the mixed surface
//! syntax onto the C grammar that rcc's parser and code generator already
//! implement, and hands the result to the backend in memory. No intermediate
//! `.c` file is written and no external C compiler is involved: the XYZ front
//! end plus rcc's own assembler and linker produce the executable.
//!
//! The same front end also runs in reverse, so C can be rewritten into XYZ and
//! XYZ can be rewritten into C as source-to-source conversions.
//!
//! Aggressive size reduction for XYZ builds:
//!   * literal arithmetic is folded at compile time,
//!   * variables initialised once with a literal are propagated,
//!   * functions not reachable from `main` are dropped before code generation,
//!   * the build defaults to the size-oriented optimiser level.

use std::collections::{HashMap, HashSet};

/// Full front end: XYZ source in, C-shaped source out (kept in memory).
pub fn front_end(src: &str, file: &str) -> Result<String, String> {
    let pythonic = looks_pythonic(src);
    let expanded = expand_python_blocks(src);
    let lowered = translate_lines(&expanded, file, pythonic)?;
    let folded = fold_constants(&lowered);
    let locals = drop_dead_locals(&folded);
    let pruned = eliminate_dead_functions(&locals);
    if std::env::var("RCC_XYZ_TRACE").is_ok() {
        eprintln!("--- xyz expanded ---\n{}", expanded);
        eprintln!("--- xyz lowered ---\n{}", lowered);
        eprintln!("--- xyz folded ---\n{}", folded);
        eprintln!("--- xyz pruned ---\n{}", pruned);
    }
    Ok(pruned)
}

/// XYZ -> C source conversion (for `-xyz2c`).
pub fn to_c(src: &str, file: &str) -> Result<String, String> {
    front_end(src, file)
}

/// C -> XYZ source conversion (for `-c2xyz`).
pub fn from_c(src: &str, file: &str) -> Result<String, String> {
    let mut out = String::new();
    for (n, raw) in src.lines().enumerate() {
        let line = raw.trim_end();
        let t = line.trim_start();
        let indent = &line[..line.len() - t.len()];
        if t.is_empty() {
            out.push('\n');
            continue;
        }
        if t.starts_with('#') || t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if let Some(head) = c_fn_to_xyz(t) {
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        if let Some(head) = c_decl_to_xyz(t, n + 1).map_err(|m| format!("{}:{}: {}", file, n + 1, m))? {
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        if let Some(head) = c_for_to_xyz(t) {
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        if let Some(head) = c_print_to_xyz(t) {
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        if let Some(head) = c_cond_to_xyz(t) {
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    Ok(out)
}

fn c_type_to_xyz(t: &str) -> String {
    match t.trim() {
        "int" => "i32".to_string(),
        "long long" => "i64".to_string(),
        "long" => "i64".to_string(),
        "short" => "i16".to_string(),
        "signed char" | "char" => "i8".to_string(),
        "unsigned char" => "u8".to_string(),
        "unsigned short" => "u16".to_string(),
        "unsigned" | "unsigned int" => "u32".to_string(),
        "unsigned long" | "unsigned long long" => "u64".to_string(),
        "double" | "float" => "f64".to_string(),
        "void" => "()".to_string(),
        other => other.to_string(),
    }
}

/// `int f(int a, char *s) {` -> `fn f(a: i32, s: str) -> i32 {`
fn c_fn_to_xyz(t: &str) -> Option<String> {
    if !t.ends_with('{') || t.starts_with("if ") || t.starts_with("for ") || t.starts_with("while ") {
        return None;
    }
    if t.starts_with("struct ") || t.starts_with("union ") || t.starts_with("enum ") || t.starts_with("switch ") {
        return None;
    }
    let open = t.find('(')?;
    let close = match_paren(t, open)?;
    if !t[close + 1..].trim_start().starts_with('{') {
        return None;
    }
    let head = t[..open].trim();
    let mut parts = head.split_whitespace().rev();
    let name = parts.next()?.to_string();
    let ret_parts: Vec<&str> = parts.collect();
    if ret_parts.is_empty() {
        return None;
    }
    let ret: String = ret_parts.into_iter().rev().collect::<Vec<_>>().join(" ");
    if name.starts_with('*') || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let params = &t[open + 1..close];
    let mut ps: Vec<String> = Vec::new();
    for p in split_top(params) {
        let p = p.trim();
        if p.is_empty() || p == "void" {
            continue;
        }
        let star = p.ends_with('*') || p.contains(" *");
        let cleaned = p.replace('*', " ");
        let toks: Vec<&str> = cleaned.split_whitespace().collect();
        if toks.is_empty() {
            continue;
        }
        let pname = toks[toks.len() - 1].to_string();
        let pty = toks[..toks.len() - 1].join(" ");
        if pty.is_empty() {
            continue;
        }
        if star && pty.trim() == "char" {
            ps.push(format!("{}: str", pname));
        } else {
            ps.push(format!("{}: {}", pname, c_type_to_xyz(&pty)));
        }
    }
    let ret = c_type_to_xyz(&ret);
    let arrow = if ret == "()" { String::new() } else { format!(" -> {}", ret) };
    Some(format!("fn {}({}){} {{", name, ps.join(", "), arrow))
}

/// `int x = 5;` -> `let x = 5;`, `double d = 1.5;` -> `let d = 1.5;`
fn c_decl_to_xyz(t: &str, _n: usize) -> Result<Option<String>, String> {
    let Some(eq) = t.find('=') else {
        return Ok(None);
    };
    if !t.ends_with(';') || t[eq..].starts_with("==") {
        return Ok(None);
    }
    let head = t[..eq].trim();
    let toks: Vec<&str> = head.split_whitespace().collect();
    if toks.len() < 2 {
        return Ok(None);
    }
    let name = toks[toks.len() - 1];
    if name.contains('(') || name.contains('[') || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Ok(None);
    }
    let ty = toks[..toks.len() - 1].join(" ");
    let value = t[eq + 1..].trim_end_matches(';').trim();
    let known = matches!(
        ty.as_str(),
        "int" | "long" | "long long" | "short" | "char" | "double" | "float" | "unsigned" | "unsigned int"
            | "unsigned char" | "unsigned short" | "unsigned long" | "signed char"
    );
    if !known {
        return Ok(None);
    }
    Ok(Some(format!("let {} = {};", name, value)))
}

fn c_for_to_xyz(t: &str) -> Option<String> {
    t.strip_prefix("for (")?;
    let close = match_paren(t, 4)?;
    if !t[close + 1..].trim_start().starts_with('{') {
        return None;
    }
    let inner = &t[5..close];
    let parts: Vec<&str> = inner.split(';').collect();
    if parts.len() != 3 {
        return None;
    }
    let init = parts[0].trim();
    let cond = parts[1].trim();
    let step = parts[2].replace(' ', "");
    let (decl, start) = init.split_once('=')?;
    let var = decl.split_whitespace().last()?.to_string();
    if step != format!("{}={}+1", var, var) && step != format!("{}=1+{}", var, var) && step != format!("{0}++", var) {
        return None;
    }
    let (l, r, op) = if let Some((l, r)) = cond.split_once("<=") {
        (l.trim(), r.trim(), "..=")
    } else if let Some((l, r)) = cond.split_once('<') {
        (l.trim(), r.trim(), "..")
    } else {
        return None;
    };
    if l != var {
        return None;
    }
    Some(format!("for {} in {}{}{} {{", var, start.trim(), op, r))
}

fn c_print_to_xyz(t: &str) -> Option<String> {
    let (call, newline) = if t.starts_with("printf(") {
        ("printf(", true)
    } else if t.starts_with("fprintf(stderr,") {
        ("fprintf(stderr, ", true)
    } else {
        return None;
    };
    let open = if call.starts_with("fprintf") { call.len() - 1 } else { 6 };
    let close = match_paren(t, open)?;
    let inner = t[open + 1..close].trim();
    let args = split_top(inner);
    if args.is_empty() {
        return None;
    }
    let mut fmt = args[0].trim().to_string();
    if !fmt.starts_with('"') {
        return None;
    }
    let extra = &args[1..];
    let mut newline = newline;
    if let Some(stripped) = fmt.strip_suffix("\\n\"") {
        fmt = format!("{}\"", stripped);
        newline = true;
    }
    let macro_name = if newline { "println" } else { "print" };
    let mut s = format!("{}!({}", macro_name, fmt);
    for a in extra {
        s.push_str(", ");
        s.push_str(a.trim());
    }
    s.push_str(");");
    Some(s)
}

fn c_cond_to_xyz(t: &str) -> Option<String> {
    for kw in ["if ", "while "] {
        if let Some(rest) = t.strip_prefix(kw) {
            let rest = rest.trim_start();
            if !rest.starts_with('(') {
                return None;
            }
            let close = match_paren(rest, 0)?;
            if !rest[close + 1..].trim_start().starts_with('{') {
                return None;
            }
            return Some(format!("{}{} {{", kw, &rest[1..close]));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// source passes
// ---------------------------------------------------------------------------

/// Turn Python style `:` + indentation blocks into braces.
fn expand_python_blocks(src: &str) -> String {
    if !looks_pythonic(src) {
        return src.to_string();
    }
    let mut out = String::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut pending: Option<(usize, String)> = None;
    for raw in src.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() {
            out.push('\n');
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        let body = line.trim_start();
        if body.starts_with('#') && !body.starts_with("#include") && !body.starts_with("#define") {
            out.push_str(&format!("{}//{}\n", " ".repeat(indent), &body[1..]));
            continue;
        }
        let mut header = body.to_string();
        let ends_colon = header.ends_with(':') && !header.ends_with("::");
        if ends_colon {
            header = header[..header.len() - 1].trim_end().to_string();
        }
        let mut opened = false;
        if let Some((pi, text)) = pending.take() {
            if indent > pi {
                out.push_str(&format!("{}{} {{\n", " ".repeat(pi), text));
                stack.push(pi);
                opened = true;
            } else {
                out.push_str(&format!("{}{}\n", " ".repeat(pi), text));
            }
        }
        while let Some(&top) = stack.last() {
            if indent <= top {
                stack.pop();
                out.push_str(&format!("{}}}\n", " ".repeat(top)));
            } else {
                break;
            }
        }
        if ends_colon {
            pending = Some((indent, header));
        } else if opened {
            // Content on the same line as a block header is already handled.
            out.push_str(&format!("{}{}\n", " ".repeat(indent), header));
        } else {
            out.push_str(&format!("{}{}\n", " ".repeat(indent), header));
        }
    }
    if let Some((pi, text)) = pending.take() {
        out.push_str(&format!("{}{}\n", " ".repeat(pi), text));
    }
    while let Some(top) = stack.pop() {
        out.push_str(&format!("{}}}\n", " ".repeat(top)));
    }
    out
}

fn looks_pythonic(src: &str) -> bool {
    src.lines().any(|l| {
        let t = l.trim_start();
        let head = t.starts_with("def ")
            || t.starts_with("elif ")
            || t == "else:"
            || t.starts_with("if ")
            || t.starts_with("for ")
            || t.starts_with("while ")
            || t.starts_with("class ");
        head && t.ends_with(':')
    })
}

/// Lower the mixed surface syntax onto the C grammar.
fn translate_lines(src: &str, file: &str, python: bool) -> Result<String, String> {
    let mut out = String::new();
    let mut struct_depth: i32 = 0;
    let mut loop_id: usize = 0;
    let mut declared: HashSet<String> = HashSet::new();

    for (n, raw) in src.lines().enumerate() {
        let line = raw.trim_end();
        let t_full = line.trim_start();
        let indent = &line[..line.len() - t_full.len()];
        let t = t_full;

        if t.is_empty() {
            out.push('\n');
            continue;
        }

        if let Some(rest) = t.strip_prefix("#include <") {
            let name = rest.trim_end_matches('>').trim();
            let mapped = match name {
                "iostream" | "iostream.h" => Some("stdio.h"),
                "cstdio" => Some("stdio.h"),
                "cstdlib" | "stdlib.h" => Some("stdlib.h"),
                "cmath" | "math.h" => Some("math.h"),
                "cstring" | "string.h" => Some("string.h"),
                "string" => Some("string.h"),
                "cctype" => Some("ctype.h"),
                "cstdint" => Some("stdint.h"),
                "climits" => Some("limits.h"),
                "cassert" => Some("assert.h"),
                "ctime" => Some("time.h"),
                "cstddef" => Some("stddef.h"),
                "vector" | "map" | "algorithm" => Some("stdlib.h"),
                _ => None,
            };
            if let Some(m) = mapped {
                out.push_str(&format!("#include <{}>\n", m));
                continue;
            }
        }

        if t.starts_with('#') {
            if t.starts_with("#[") || t.starts_with("#!") {
                continue;
            }
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if t.starts_with("use ")
            || t.starts_with("pub use ")
            || t.starts_with("mod ")
            || t.starts_with("extern crate")
            || t.starts_with("template")
            || t.starts_with("package ")
            || t.starts_with("import ")
        {
            continue;
        }

        // Visibility and other decorative modifiers.
        let mut body = t.to_string();
        loop {
            let mut changed = false;
            for p in [
                "pub(crate) ",
                "pub(super) ",
                "pub ",
                "public ",
                "private ",
                "protected ",
                "static ",
                "final ",
                "abstract ",
                "async ",
                "unsafe ",
                "override ",
                "const fn ",
            ] {
                if let Some(r) = body.strip_prefix(p) {
                    body = r.to_string();
                    changed = true;
                    break;
                }
            }
            if !changed {
                break;
            }
        }

        if struct_depth > 0 {
            let opens = body.matches('{').count() as i32;
            let closes = body.matches('}').count() as i32;
            if closes > 0 {
                struct_depth += opens - closes;
                out.push_str(&format!("{}}};\n", indent));
                continue;
            }
            let fb = body.trim();
            if fb == "public:" || fb == "private:" || fb == "protected:" {
                continue;
            }
            let field = fb.trim_end_matches(',').trim();
            if field.is_empty() {
                continue;
            }
            if let Some((name, ty)) = field.split_once(':') {
                if !name.contains(' ') && !ty.contains('=') {
                    out.push_str(&format!("{}{} {};\n", indent, ctype(ty.trim()), name.trim()));
                    continue;
                }
            }
            out.push_str(line);
            out.push('\n');
            continue;
        }

        if (body.starts_with("struct ") || body.starts_with("class "))
            && body.contains('{')
            && !body.contains(';')
        {
            let mut b = body.clone();
            if b.starts_with("class ") {
                b = b.replacen("class ", "struct ", 1);
            }
            b = strip_generics(&b);
            let opens = b.matches('{').count() as i32;
            let closes = b.matches('}').count() as i32;
            out.push_str(&format!("{}{}\n", indent, b));
            struct_depth = (opens - closes).max(0);
            continue;
        }

        if let Some(rest) = body.strip_prefix("fn ") {
            let head = translate_fn(rest).map_err(|m| format!("{}:{}: {}", file, n + 1, m))?;
            remember_fn(&head, &mut declared);
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        if let Some(rest) = body.strip_prefix("def ") {
            let head = translate_py_fn(rest).map_err(|m| format!("{}:{}: {}", file, n + 1, m))?;
            remember_fn(&head, &mut declared);
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        if let Some(rest) = body.strip_prefix("func ") {
            let head = translate_go_fn(rest).map_err(|m| format!("{}:{}: {}", file, n + 1, m))?;
            remember_fn(&head, &mut declared);
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }

        if body.starts_with("let ") || body.starts_with("auto ") || body.starts_with("var ") {
            let kw = if body.starts_with("let ") {
                4
            } else if body.starts_with("auto ") {
                5
            } else {
                4
            };
            let decl = translate_let(&body[kw..].trim_start(), &declared)
                .map_err(|m| format!("{}:{}: {}", file, n + 1, m))?;
            remember_var(&decl, &mut declared);
            out.push_str(&format!("{}{}\n", indent, decl));
            continue;
        }

        if let Some(decl) = translate_print(&body).map_err(|m| format!("{}:{}: {}", file, n + 1, m))? {
            out.push_str(&format!("{}{}\n", indent, decl));
            continue;
        }

        if let Some(rest) = body.strip_prefix("loop") {
            if rest.trim_start().starts_with('{') {
                out.push_str(&format!("{}for (;;) {{\n", indent));
                continue;
            }
        }
        if let Some(rest) = body.strip_prefix("for ") {
            if let Some(head) = translate_for_line(rest, &mut loop_id) {
                out.push_str(&format!("{}{}\n", indent, head));
                continue;
            }
        }

        if let Some(head) = translate_cond(&body) {
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }

        // Go short declaration: `x := 5;`
        if let Some(head) = translate_short_decl(&body, &declared) {
            remember_var(&head, &mut declared);
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        // R assignment: `x <- 5`
        if let Some(head) = translate_r_assign(&body, &declared) {
            remember_var(&head, &mut declared);
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        // Java reference type declarations: `String s = "hi";`
        if let Some(head) = translate_ref_decl(&body) {
            remember_var(&head, &mut declared);
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }
        // Java object calls: `System.out.println(...)`
        if let Some(head) = translate_java_out(&body)? {
            out.push_str(&format!("{}{}\n", indent, head));
            continue;
        }

        let mut l = map_outside_strings(&body, |code| {
            let mut c = code.to_string();
            c = c.replace("nullptr", "0");
            c = c.replace("true", "1");
            c = c.replace("false", "0");
            c = c.replace("std::", "");
            c = c.replace("nil", "0");
            c
        });
        l = convert_casts(&l);
        // Python has no statement terminators; add them here.
        if python {
            let tr = l.trim_end();
            if !tr.is_empty()
                && !tr.ends_with(';')
                && !tr.ends_with('{')
                && !tr.ends_with('}')
                && !tr.ends_with(',')
            {
                l.push(';');
            }
        }
        out.push_str(&format!("{}{}\n", indent, l));
    }

    Ok(out)
}

fn remember_fn(head: &str, declared: &mut HashSet<String>) {
    let toks: Vec<&str> = head.split_whitespace().collect();
    for t in &toks {
        if let Some(p) = t.find('(') {
            let name = t[..p].trim();
            if !name.is_empty() {
                declared.insert(name.to_string());
            }
        }
    }
}

fn remember_var(decl: &str, declared: &mut HashSet<String>) {
    let before = decl.split('=').next().unwrap_or(decl);
    if let Some(name) = before.split_whitespace().last() {
        let name = name.trim().trim_end_matches(';');
        if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.is_empty() {
            declared.insert(name.to_string());
        }
    }
}

struct FnInfo {
    name: String,
}

fn split_field(_s: &str) -> Option<(String, String)> {
    None
}

fn strip_generics(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '<' if depth >= 0 => depth += 1,
            '>' if depth > 0 => depth -= 1,
            _ if depth > 0 => {}
            _ => out.push(c),
        }
    }
    out
}

pub fn ctype(t: &str) -> String {
    let t = t.trim();
    let (base, by_ref) = match t.strip_prefix('&') {
        Some(rest) => {
            let rest = rest.trim_start();
            let rest = rest.strip_prefix("mut ").unwrap_or(rest).trim();
            (rest, true)
        }
        None => (t, false),
    };
    let base = base.trim_end_matches(',');
    let c = match base {
        "i8" => "signed char",
        "i16" => "short",
        "i32" => "int",
        "i64" => "long long",
        "i128" => "__int128",
        "u8" => "unsigned char",
        "u16" => "unsigned short",
        "u32" => "unsigned",
        "u64" => "unsigned long long",
        "usize" => "unsigned long",
        "isize" => "long",
        "f32" => "float",
        "f64" => "double",
        "bool" => "int",
        "char" => "char",
        "str" => "char",
        "String" => "char",
        "CStr" => "char",
        "()" => "void",
        "void" => "void",
        _ => return base.to_string(),
    };
    if by_ref {
        format!("{} *", c)
    } else {
        c.to_string()
    }
}

fn translate_fn(rest: &str) -> Result<String, String> {
    let rest = strip_generics(rest);
    let name_end = rest
        .find(|c: char| c == '(' || c == ' ')
        .ok_or_else(|| "function header needs a parameter list".to_string())?;
    let name = rest[..name_end].trim().to_string();
    let open = name_end
        + rest[name_end..]
            .find('(')
            .ok_or_else(|| "function header needs a parameter list".to_string())?;
    let close = match_paren(&rest, open).ok_or_else(|| "unbalanced ')' in parameters".to_string())?;
    let params = &rest[open + 1..close];
    let after = rest[close + 1..].trim_start();
    let mut ret = String::new();
    if let Some(r) = after.strip_prefix("->") {
        let r = r.trim_start();
        let end = r.find('{').unwrap_or(r.len());
        ret = ctype(r[..end].trim());
    }
    if ret.is_empty() || ret == "void" {
        ret = if name == "main" { "int".to_string() } else { "void".to_string() };
    }
    let mut ps: Vec<String> = Vec::new();
    for p in split_top(params) {
        let p = p.trim();
        if p.is_empty() || p.ends_with("self") {
            continue;
        }
        let mut p = p.to_string();
        if let Some(x) = p.strip_prefix("mut ") {
            p = x.to_string();
        }
        match p.split_once(':') {
            Some((pn, ty)) => ps.push(format!("{} {}", ctype(ty.trim()), pn.trim())),
            None => ps.push(p),
        }
    }
    let params = if ps.is_empty() { "void".to_string() } else { ps.join(", ") };
    Ok(format!("{} {}({}) {{", ret, name, params))
}

/// Python `def name(args):`
fn translate_py_fn(rest: &str) -> Result<String, String> {
    let open = rest
        .find('(')
        .ok_or_else(|| "def needs a parameter list".to_string())?;
    let name = rest[..open].trim().to_string();
    let close = match_paren(rest, open).ok_or_else(|| "unbalanced ')' in parameters".to_string())?;
    let ps: Vec<String> = split_top(&rest[open + 1..close])
        .into_iter()
        .map(|p| {
            let p = p.trim();
            if p.is_empty() {
                return String::new();
            }
            match p.split_once('=') {
                Some((n, _)) => format!("long long {}", n.trim()),
                None => format!("long long {}", p),
            }
        })
        .filter(|s| !s.is_empty())
        .collect();
    let params = if ps.is_empty() { "void".to_string() } else { ps.join(", ") };
    let ret = if name == "main" { "int" } else { "long long" };
    Ok(format!("{} {}({}) {{", ret, name, params))
}

/// Go `func name(a int, b int) int {`
fn translate_go_fn(rest: &str) -> Result<String, String> {
    let open = rest
        .find('(')
        .ok_or_else(|| "func needs a parameter list".to_string())?;
    let name = rest[..open].trim().to_string();
    let close = match_paren(rest, open).ok_or_else(|| "unbalanced ')' in parameters".to_string())?;
    let mut ret = String::new();
    let after = rest[close + 1..].trim_start();
    if !after.starts_with('{') {
        let end = after.find('{').unwrap_or(after.len());
        let ty = after[..end].trim();
        if !ty.is_empty() {
            ret = ctype(ty);
        }
    }
    if ret.is_empty() {
        ret = if name == "main" { "int".to_string() } else { "void".to_string() };
    }
    let raw = split_top(&rest[open + 1..close]);
    let mut ps: Vec<String> = Vec::new();
    let mut last_ty = String::new();
    for p in raw.into_iter().rev() {
        let p = p.trim().to_string();
        if p.is_empty() {
            continue;
        }
        let toks: Vec<&str> = p.split_whitespace().collect();
        if toks.len() >= 2 {
            last_ty = toks[toks.len() - 1].to_string();
            let pn = toks[toks.len() - 2].to_string();
            ps.push(format!("{} {}", last_ty, pn));
        } else if toks.len() == 1 && !last_ty.is_empty() {
            ps.push(format!("{} {}", last_ty, toks[0]));
        } else if toks.len() == 1 {
            ps.push(toks[0].to_string());
        }
    }
    ps.reverse();
    let params = if ps.is_empty() { "void".to_string() } else { ps.join(", ") };
    Ok(format!("{} {}({}) {{", ret, name, params))
}

fn translate_let(rest: &str, _declared: &HashSet<String>) -> Result<String, String> {
    let mut s = rest.trim_start();
    for p in ["mut ", "ref ", "val ", "var "] {
        if let Some(x) = s.strip_prefix(p) {
            s = x.trim_start();
        }
    }
    let name_end = s
        .find([':', '='])
        .ok_or_else(|| "declaration needs `name = value`".to_string())?;
    let name = s[..name_end].trim();
    let mut tail = &s[name_end..];
    let mut ty = String::new();
    if let Some(x) = tail.strip_prefix(':') {
        let eq = x
            .find('=')
            .ok_or_else(|| "declaration with a type needs `= value`".to_string())?;
        ty = ctype(x[..eq].trim());
        tail = &x[eq..];
    }
    // Go `var x int = 5` -> tail starts with a type then '='
    if let Some(eq) = tail.find('=') {
        if eq > 0 {
            let maybe_ty = tail[..eq].trim();
            if !maybe_ty.is_empty() && ty.is_empty() && !maybe_ty.starts_with('=') {
                ty = ctype(maybe_ty);
            }
        }
    }
    let expr = tail
        .rsplit_once('=')
        .map(|(_, v)| v.trim())
        .ok_or_else(|| "declaration needs `=` before the value".to_string())?;
    let expr = if expr.ends_with(';') {
        expr.to_string()
    } else {
        format!("{};", expr)
    };
    if ty.is_empty() {
        ty = infer_type(&expr);
    }
    Ok(format!("{} {} = {}", ty, name, expr))
}

fn infer_type(expr: &str) -> String {
    let e = expr.trim().trim_end_matches(';').trim();
    if e.starts_with('"') {
        return "char *".to_string();
    }
    if e.starts_with('\'') && e.ends_with('\'') && e.matches('\'').count() == 2 {
        return "char".to_string();
    }
    let mut in_str = false;
    let mut escaped = false;
    let cs: Vec<char> = e.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            i += 1;
            continue;
        }
        if c == '.' && i + 1 < cs.len() && cs[i + 1].is_ascii_digit() {
            return "double".to_string();
        }
        i += 1;
    }
    if e.ends_with("f32") || e.ends_with("f64") {
        return "double".to_string();
    }
    "int".to_string()
}

fn translate_print(body: &str) -> Result<Option<String>, String> {
    // Go / Java prefixes reduce to the same macros.
    for (pfx, mac, nl, err) in [
        ("fmt.Println(", "println", true, false),
        ("fmt.Printf(", "printf", false, false),
        ("fmt.Print(", "print", false, false),
        ("System.out.println(", "println", true, false),
        ("System.out.print(", "print", false, false),
        ("fmt.Fprintln(", "println", true, false),
    ] {
        if body.starts_with(pfx) {
            let close = match_paren(body, pfx.len() - 1)
                .ok_or_else(|| "unbalanced ')' in print call".to_string())?;
            let inner = body[pfx.len()..close].trim().to_string();
            return Ok(Some(build_print(mac, nl, err, &inner)?));
        }
    }
    let (mac, newline, to_err) = if body.starts_with("println!") {
        ("println", true, false)
    } else if body.starts_with("print!") {
        ("print", false, false)
    } else if body.starts_with("eprintln!") {
        ("eprintln", true, true)
    } else if body.starts_with("eprint!") {
        ("eprint", false, true)
    } else if body.starts_with("println(") {
        ("println", true, false)
    } else if body.starts_with("print(") {
        ("print", false, false)
    } else {
        return Ok(None);
    };
    let mac_len = if body.starts_with("println!") || body.starts_with("print!") {
        mac.len() + 1
    } else {
        mac.len()
    };
    let rest = body[mac_len..].trim_start();
    let open = rest
        .find('(')
        .ok_or_else(|| format!("`{}` needs parentheses", mac))?;
    let close = match_paren(rest, open).ok_or_else(|| format!("unbalanced ')' in `{}`", mac))?;
    let inner = rest[open + 1..close].trim().to_string();
    Ok(Some(build_print(mac, newline, to_err, &inner)?))
}

fn build_print(mac: &str, newline: bool, to_err: bool, inner: &str) -> Result<String, String> {
    let (lit, args_text) = match inner.find('"') {
        Some(q) => {
            let end = match_string(inner, q).ok_or_else(|| "unterminated string literal".to_string())?;
            let lit = &inner[q + 1..end];
            let after = inner[end + 1..].trim_start();
            let args = after.strip_prefix([',', '+']).unwrap_or("").trim();
            (lit.to_string(), args.to_string())
        }
        None => {
            // No literal: a bare value print, e.g. Python `print(x)`.
            let ty_conv = if inner.starts_with('"') { "%s" } else { "%d" };
            return Ok(format!(
                "printf(\"{}\\n\", {});",
                ty_conv,
                inner.trim()
            ));
        }
    };
    let args: Vec<String> = if args_text.is_empty() {
        Vec::new()
    } else {
        split_top(&args_text)
            .into_iter()
            .map(|a| convert_casts(a.trim()))
            .collect()
    };
    let (mut fmt, mut used) = fill_format(&lit, &args);
    // `print("x =", x)` style: no placeholders, so conversions are appended.
    if used.is_empty() && !args.is_empty() && !fmt.contains('%') {
        for a in &args {
            fmt.push_str(if a.starts_with('"') {
                "%s"
            } else if a.starts_with('\'') {
                "%c"
            } else {
                "%d"
            });
            used.push(a.clone());
        }
    }
    // An explicit `%d` in the literal means the arguments are already matched.
    if used.is_empty() && !args.is_empty() && fmt.contains('%') {
        used = args.clone();
    }
    if newline && !fmt.ends_with("\\n") {
        fmt.push_str("\\n");
    }
    if to_err {
        let mut s = format!("fprintf(stderr, \"{}\"", fmt);
        for a in &used {
            s.push_str(", ");
            s.push_str(a);
        }
        s.push_str(");");
        return Ok(s);
    }
    let mut s = format!("printf(\"{}\"", fmt);
    for a in &used {
        s.push_str(", ");
        s.push_str(a);
    }
    s.push_str(");");
    let _ = mac;
    Ok(s)
}

fn translate_for_line(rest: &str, loop_id: &mut usize) -> Option<String> {
    if let Some((var, rng)) = rest.split_once(" in ") {
        let var = var.trim();
        let bounds = rng.trim().trim_end_matches('{').trim();
        // Python: for i in range(0, n)
        if let Some(py) = bounds.strip_prefix("range(") {
            let close = match_paren(bounds, 5)?;
            let args = split_top(&bounds[6..close]);
            let (a, b) = match args.len() {
                1 => ("0".to_string(), args[0].trim().to_string()),
                2 => (args[0].trim().to_string(), args[1].trim().to_string()),
                _ => return None,
            };
            let name = if var == "_" {
                *loop_id += 1;
                format!("__xyz_i{}", loop_id)
            } else {
                var.to_string()
            };
            return Some(format!(
                "for (long long {n} = {a}; {n} < {b}; {n} = {n} + 1) {{",
                n = name,
                a = a,
                b = b
            ));
        }
        *loop_id += 1;
        let (a, b, incl) = if let Some((a, b)) = bounds.split_once("..=") {
            (a, b, true)
        } else if let Some((a, b)) = bounds.split_once("..") {
            (a, b, false)
        } else {
            // Go: for i := 0; i < n; i++
            return translate_go_for(rest);
        };
        let name = if var == "_" {
            format!("__xyz_i{}", loop_id)
        } else {
            var.to_string()
        };
        let cmp = if incl { "<=" } else { "<" };
        return Some(format!(
            "for (long long {n} = {a}; {n} {c} {b}; {n} = {n} + 1) {{",
            n = name,
            a = a.trim(),
            c = cmp,
            b = b.trim()
        ));
    }
    translate_go_for(rest)
}

fn translate_go_for(rest: &str) -> Option<String> {
    let rest = rest.trim();
    let inner = rest.strip_suffix('{')?.trim();
    let parts: Vec<&str> = inner.split(';').collect();
    if parts.len() != 3 {
        return None;
    }
    let init = parts[0].trim().replace(":=", "=");
    let init = init.trim();
    let (head, start) = init.split_once('=')?;
    let mut head_toks: Vec<&str> = head.split_whitespace().collect();
    if head_toks.len() == 1 {
        head_toks.insert(0, "int");
    }
    Some(format!(
        "for ({} = {}; {}; {}) {{",
        head_toks.join(" "),
        start.trim(),
        parts[1].trim(),
        parts[2].trim()
    ))
}

fn translate_cond(body: &str) -> Option<String> {
    for kw in ["if ", "while "] {
        if let Some(rest) = body.strip_prefix(kw) {
            let cond = rest.trim_end();
            let cond = cond.strip_suffix('{').unwrap_or(cond).trim_end();
            return Some(format!("{}({}) {{", kw, cond));
        }
    }
    for pfx in ["} else if ", "else if "] {
        if let Some(rest) = body.strip_prefix(pfx) {
            let cond = rest.trim_end();
            let cond = cond.strip_suffix('{').unwrap_or(cond).trim_end();
            let lead = if pfx.starts_with('}') { "} else if " } else { "else if " };
            return Some(format!("{}({}) {{", lead, cond));
        }
    }
    if body == "else:" || body == "else {" {
        return Some("else {".to_string());
    }
    None
}

fn translate_short_decl(body: &str, declared: &HashSet<String>) -> Option<String> {
    let (left, right) = body.split_once(":=")?;
    let name = left.trim();
    if name.contains(' ') || name.is_empty() || declared.contains(name) {
        return None;
    }
    let value = right.trim().trim_end_matches(';');
    let ty = infer_type(value);
    Some(format!("{} {} = {};", ty, name, value))
}

fn translate_r_assign(body: &str, declared: &HashSet<String>) -> Option<String> {
    let (left, right) = body.split_once("<-")?;
    let name = left.trim();
    if name.is_empty() || name.contains(' ') {
        return None;
    }
    let value = right.trim().trim_end_matches(';');
    if declared.contains(name) {
        return Some(format!("{} = {};", name, value));
    }
    let ty = infer_type(value);
    Some(format!("{} {} = {};", ty, name, value))
}

fn translate_ref_decl(body: &str) -> Option<String> {
    for (ty, cty) in [("String ", "char *"), ("char* ", "char *"), ("object ", "void *")] {
        if let Some(rest) = body.strip_prefix(ty) {
            if let Some(eq) = rest.find('=') {
                let name = rest[..eq].trim();
                if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !name.is_empty() {
                    let value = rest[eq + 1..].trim();
                    return Some(format!("{}{} = {}", cty, name, value));
                }
            }
        }
    }
    None
}

fn translate_java_out(body: &str) -> Result<Option<String>, String> {
    if body.starts_with("System.out.") || body.starts_with("fmt.") {
        let mac = if body.contains("println") {
            ("println", true, false)
        } else if body.contains("printf") {
            ("printf", false, false)
        } else {
            ("print", false, false)
        };
        let open = body.find('(').unwrap_or(body.len());
        let close = match_paren(body, open).ok_or_else(|| "unbalanced ')' in print call".to_string())?;
        let inner = body[open + 1..close].trim().to_string();
        return Ok(Some(build_print(mac.0, mac.1, mac.2, &inner)?));
    }
    Ok(None)
}

fn convert_casts(s: &str) -> String {
    let mut out = s.to_string();
    let mut guard = 0;
    loop {
        guard += 1;
        if guard > 32 {
            break;
        }
        let Some(pos) = out.find(" as ") else {
            break;
        };
        let after = &out[pos + 4..];
        let tend = after
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
            .unwrap_or(after.len());
        let ty = after[..tend].trim();
        if ty.is_empty() {
            break;
        }
        let cty = ctype(ty);
        if cty == ty && !is_rust_type(ty) {
            break;
        }
        let left = &out[..pos];
        let trimmed = left.trim_end();
        let start = trimmed
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == ')'))
            .map(|i| i + 1)
            .unwrap_or(0);
        let operand = trimmed[start..].to_string();
        if operand.is_empty() {
            break;
        }
        let new_left = format!("{}({})({})", &trimmed[..start], cty, operand);
        let rest = &after[tend..];
        out = format!("{}{}", new_left, rest);
    }
    out
}

fn is_rust_type(t: &str) -> bool {
    matches!(
        t,
        "i8" | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "usize"
            | "isize"
            | "f32"
            | "f64"
            | "bool"
            | "str"
            | "String"
    )
}

fn fill_format(lit: &str, args: &[String]) -> (String, Vec<String>) {
    let cs: Vec<char> = lit.chars().collect();
    let mut fmt = String::new();
    let mut used: Vec<String> = Vec::new();
    let mut ai = 0usize;
    let mut i = 0usize;
    while i < cs.len() {
        let c = cs[i];
        if c == '{' {
            if i + 1 < cs.len() && cs[i + 1] == '{' {
                fmt.push('{');
                i += 2;
                continue;
            }
            let mut j = i + 1;
            while j < cs.len() && cs[j] != '}' {
                j += 1;
            }
            let spec: String = cs[i + 1..j.min(cs.len())].iter().collect();
            let arg = args.get(ai).cloned().unwrap_or_default();
            ai += 1;
            let conv = if let Some(s) = spec.strip_prefix(':') {
                if let Some(p) = s.strip_prefix('.') {
                    let digits: String = p.chars().take_while(|c| c.is_ascii_digit()).collect();
                    let prec = if digits.is_empty() { "2".to_string() } else { digits };
                    if s.contains('x') {
                        "%d".to_string()
                    } else {
                        format!("%.{}f", prec)
                    }
                } else if s.contains('x') {
                    "%x".to_string()
                } else {
                    "%d".to_string()
                }
            } else if spec.is_empty() {
                if arg.starts_with('"') {
                    "%s".to_string()
                } else if arg.starts_with('\'') {
                    "%c".to_string()
                } else {
                    "%d".to_string()
                }
            } else {
                "%d".to_string()
            };
            fmt.push_str(&conv);
            if !arg.is_empty() {
                used.push(arg);
            }
            i = j + 1;
            continue;
        }
        if c == '}' && i + 1 < cs.len() && cs[i + 1] == '}' {
            fmt.push('}');
            i += 2;
            continue;
        }
        fmt.push(c);
        i += 1;
    }
    (fmt, used)
}

fn map_outside_strings(line: &str, f: impl Fn(&str) -> String) -> String {
    let cs: Vec<char> = line.chars().collect();
    let mut out = String::new();
    let mut code = String::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '"' {
            out.push_str(&f(&code));
            code.clear();
            out.push('"');
            i += 1;
            while i < cs.len() {
                let c = cs[i];
                out.push(c);
                if c == '\\' && i + 1 < cs.len() {
                    out.push(cs[i + 1]);
                    i += 2;
                    continue;
                }
                i += 1;
                if c == '"' {
                    break;
                }
            }
            continue;
        }
        code.push(cs[i]);
        i += 1;
    }
    out.push_str(&f(&code));
    out
}

fn match_paren(s: &str, open: usize) -> Option<usize> {
    let cs: Vec<char> = s.chars().collect();
    let mut depth = 0i32;
    let mut i = open;
    while i < cs.len() {
        match cs[i] {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

fn match_string(s: &str, open: usize) -> Option<usize> {
    let cs: Vec<char> = s.chars().collect();
    let mut i = open + 1;
    while i < cs.len() {
        match cs[i] {
            '\\' => i += 2,
            '"' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

fn split_top(s: &str) -> Vec<String> {
    let cs: Vec<char> = s.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut depth = 0i32;
    let mut i = 0;
    let mut in_str = false;
    while i < cs.len() {
        let c = cs[i];
        if in_str {
            cur.push(c);
            if c == '\\' && i + 1 < cs.len() {
                cur.push(cs[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match c {
            '"' => {
                in_str = true;
                cur.push(c);
            }
            '(' | '[' | '{' | '<' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                cur.push(c);
            }
            '>' => {
                if depth > 0 {
                    depth -= 1;
                }
                cur.push(c);
            }
            ',' if depth == 0 => {
                out.push(cur.clone());
                cur.clear();
            }
            _ => cur.push(c),
        }
        i += 1;
    }
    if !cur.trim().is_empty() || !out.is_empty() {
        out.push(cur);
    }
    out
}

// ---------------------------------------------------------------------------
// size passes
// ---------------------------------------------------------------------------

/// Fold literal arithmetic and propagate single-assignment constants.
pub fn fold_constants(src: &str) -> String {
    let mut cur = src.to_string();
    for _ in 0..4 {
        let next = const_pass(&cur);
        if next == cur {
            return next;
        }
        cur = next;
    }
    cur
}

/// One round of folding plus propagation.
fn const_pass(src: &str) -> String {
    let mut lines: Vec<String> = src.lines().map(fold_line).collect();
    let mut depth = 0i32;
    let mut depths: Vec<i32> = Vec::with_capacity(lines.len());
    for l in &lines {
        depths.push(depth);
        depth += count_char(l, '{') - count_char(l, '}');
    }
    let params = collect_params(&lines);
    let mut cands: Vec<(usize, String, String, i32)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if let Some((name, value)) = parse_simple_const(line) {
            if params.contains(&name) {
                continue;
            }
            cands.push((i, name, value, depths[i]));
        }
    }
    let mut ok: Vec<(usize, String, String, i32)> = Vec::new();
    for (i, name, value, d) in cands {
        let mut safe = true;
        for (j, other) in lines.iter().enumerate() {
            if j == i {
                continue;
            }
            let code = strip_strings(other);
            if assigns_to(&code, &name)
                || used_as_value(&code, &name)
                || (contains_word(&code, &name) && (depths[j] < d || j < i))
            {
                safe = false;
                break;
            }
        }
        if safe {
            ok.push((i, name, value, d));
        }
    }
    if !ok.is_empty() {
        let consts: Vec<(String, String)> = ok
            .iter()
            .map(|(_, n, v, _)| (n.clone(), v.clone()))
            .collect();
        let decls: HashSet<usize> = ok.iter().map(|(i, _, _, _)| *i).collect();
        for (j, line) in lines.iter_mut().enumerate() {
            if decls.contains(&j) {
                continue;
            }
            let skip = declared_on_line(line);
            *line = propagate_line(line, &consts, &skip);
        }
        // Folding again catches the arithmetic the propagation just exposed.
        lines = lines.into_iter().map(|l| fold_line(&l)).collect();
    }
    let mut out = String::new();
    for l in lines {
        out.push_str(&l);
        out.push('\n');
    }
    out
}

/// Parameter names of every function header in the unit.
fn collect_params(lines: &[String]) -> HashSet<String> {
    let mut set = HashSet::new();
    for line in lines {
        let t = line.trim();
        if !t.ends_with('{') || !t.contains('(') {
            continue;
        }
        if t.starts_with("if ") || t.starts_with("for ") || t.starts_with("while ") || t.starts_with("switch ") {
            continue;
        }
        let open = match t.find('(') {
            Some(o) => o,
            None => continue,
        };
        let close = match match_paren(t, open) {
            Some(c) => c,
            None => continue,
        };
        for p in split_top(&t[open + 1..close]) {
            let toks: Vec<&str> = p.split_whitespace().collect();
            if let Some(last) = toks.last() {
                let name = last.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
                if !name.is_empty() {
                    set.insert(name.to_string());
                }
            }
        }
    }
    set
}

/// `int name = <literal>;` with nothing else on the line.
fn parse_simple_const(line: &str) -> Option<(String, String)> {
    let t = line.trim();
    if !t.ends_with(';') || t.contains('(') || t.contains('[') || t.contains("==") {
        return None;
    }
    let (lhs, rhs) = t.split_once('=')?;
    if rhs.contains('=') {
        return None;
    }
    let toks: Vec<&str> = lhs.split_whitespace().collect();
    if toks.len() != 2 {
        return None;
    }
    let (ty, name) = (toks[0], toks[1]);
    if !matches!(
        ty,
        "int" | "long" | "long long" | "short" | "char" | "double" | "float" | "unsigned"
    ) {
        return None;
    }
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let value = rhs.trim().trim_end_matches(';').trim().to_string();
    if !is_literal(&value) {
        return None;
    }
    Some((name.to_string(), value))
}

fn contains_word(code: &str, name: &str) -> bool {
    let cs: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let word: String = cs[start..i].iter().collect();
            if word == name {
                return true;
            }
            continue;
        }
        i += 1;
    }
    false
}

/// True when `name` is assigned (not declared-and-initialised) somewhere.
fn assigns_to(code: &str, name: &str) -> bool {
    let cs: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let word: String = cs[start..i].iter().collect();
            if word == name {
                let mut k = i;
                while k < cs.len() && cs[k] == ' ' {
                    k += 1;
                }
                if let Some(&nc) = cs.get(k) {
                    let next_char = cs.get(k + 1).copied();
                    if nc == '=' && next_char != Some('=') {
                        return true;
                    }
                    if (nc == '+' || nc == '-' || nc == '*' || nc == '/' || nc == '%' || nc == '&' || nc == '|')
                        && next_char == Some('=')
                    {
                        return true;
                    }
                    if nc == '+' || nc == '-' {
                        if next_char == Some(nc) {
                            return true;
                        }
                    }
                }
            }
            continue;
        }
        i += 1;
    }
    false
}

/// True when `name` is called, indexed or addressed, so it is not a plain value.
fn used_as_value(code: &str, name: &str) -> bool {
    let cs: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let word: String = cs[start..i].iter().collect();
            if word == name {
                let prev = cs[..start].iter().rev().skip_while(|c| **c == ' ').next().copied();
                let next = cs.get(i).copied();
                if next == Some('(') || next == Some('[') || prev == Some('&') || prev == Some('.') {
                    return true;
                }
            }
            continue;
        }
        i += 1;
    }
    false
}

/// Names a line itself declares, so propagation leaves them alone.
fn declared_on_line(line: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    let t = line.trim();
    // A function header declares its parameters and its own name.
    if t.ends_with('{') && t.contains('(') && !t.starts_with("if ") && !t.starts_with("for ") && !t.starts_with("while ") {
        let cs: Vec<char> = t.chars().collect();
        let mut i = 0;
        while i < cs.len() {
            if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
                let start = i;
                while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                    i += 1;
                }
                let word: String = cs[start..i].iter().collect();
                set.insert(word);
                continue;
            }
            i += 1;
        }
        return set;
    }
    for ty in [
        "int", "long long", "long", "short", "char", "double", "float", "unsigned", "auto", "let", "var",
    ] {
        if let Some(rest) = t.strip_prefix(ty) {
            let rest = rest.trim_start();
            let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
            if let Some(end) = end {
                let name = &rest[..end];
                if !name.is_empty() {
                    set.insert(name.to_string());
                }
            }
        }
    }
    set
}

fn is_literal(s: &str) -> bool {
    if s.is_empty() {
        return false;
    }
    let body = s.trim_start_matches('-');
    if body.is_empty() {
        return false;
    }
    if body.starts_with("0x") || body.starts_with("0X") || body.starts_with("0b") {
        return body[2..].chars().all(|c| c.is_ascii_hexdigit());
    }
    let mut digits = 0;
    let mut dots = 0;
    for c in body.chars() {
        if c.is_ascii_digit() {
            digits += 1;
        } else if c == '.' {
            dots += 1;
        } else if c == 'f' || c == 'F' || c == 'u' || c == 'U' || c == 'l' || c == 'L' {
            // suffix
        } else {
            return false;
        }
    }
    digits > 0 && dots <= 1
}

fn strip_strings(s: &str) -> String {
    map_outside_strings(s, |code| code.to_string())
}

fn propagate_line(line: &str, consts: &[(String, String)], skip: &HashSet<String>) -> String {
    if consts.is_empty() {
        return line.to_string();
    }
    map_outside_strings(line, |code| {
        let cs: Vec<char> = code.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < cs.len() {
            let c = cs[i];
            if c.is_ascii_alphabetic() || c == '_' {
                let start = i;
                while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                    i += 1;
                }
                let word: String = cs[start..i].iter().collect();
                let prev = code[..start].trim_end().chars().last();
                let member = prev == Some('.');
                let called = cs.get(i) == Some(&'(') || cs.get(i) == Some(&'[');
                if !member && !called && !skip.contains(&word) {
                    if let Some((_, value)) = consts.iter().find(|(n, _)| n == &word) {
                        out.push_str(value);
                        continue;
                    }
                }
                out.push_str(&word);
                continue;
            }
            out.push(c);
            i += 1;
        }
        out
    })
}

fn fold_line(line: &str) -> String {
    map_outside_strings(line, |code| {
        let mut out = code.to_string();
        let mut guard = 0;
        loop {
            guard += 1;
            if guard > 64 {
                break;
            }
            match find_literal_op(&out) {
                Some((start, end, value)) => {
                    out = format!("{}{}{}", &out[..start], value, &out[end..]);
                }
                None => break,
            }
        }
        out
    })
}

/// Locate `A op B` where both sides are numeric literals.
fn find_literal_op(s: &str) -> Option<(usize, usize, String)> {
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if !cs[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        let mut j = i;
        while j < cs.len() && (cs[j].is_ascii_digit() || cs[j] == '.') {
            j += 1;
        }
        let left: String = cs[start..j].iter().collect();
        let mut k = j;
        while k < cs.len() && cs[k] == ' ' {
            k += 1;
        }
        if k >= cs.len() {
            break;
        }
        let op = cs[k];
        if !matches!(op, '+' | '-' | '*' | '/' | '%') {
            i = j;
            continue;
        }
        // Avoid `++`, `--`, `+=` and pointer arrows.
        if let Some(nx) = cs.get(k + 1) {
            if *nx == op || *nx == '=' {
                i = j;
                continue;
            }
        }
        let mut m = k + 1;
        while m < cs.len() && cs[m] == ' ' {
            m += 1;
        }
        let rstart = m;
        if let Some(&'-') = cs.get(m) {
            m += 1;
        }
        while m < cs.len() && (cs[m].is_ascii_digit() || cs[m] == '.') {
            m += 1;
        }
        if m == rstart {
            i = j;
            continue;
        }
        let right: String = cs[rstart..m].iter().collect();
        if right == "-" {
            i = j;
            continue;
        }
        if !left.contains('.') && !right.contains('.') {
            let a: i64 = left.parse().ok()?;
            let b: i64 = right.parse().ok()?;
            let v = match op {
                '+' => a.checked_add(b),
                '-' => a.checked_sub(b),
                '*' => a.checked_mul(b),
                '/' => {
                    if b == 0 {
                        None
                    } else {
                        a.checked_div(b)
                    }
                }
                '%' => {
                    if b == 0 {
                        None
                    } else {
                        a.checked_rem(b)
                    }
                }
                _ => None,
            };
            if let Some(v) = v {
                return Some((start, m, v.to_string()));
            }
            i = j;
            continue;
        }
        let a: f64 = left.parse().ok()?;
        let b: f64 = right.parse().ok()?;
        let v = match op {
            '+' => Some(a + b),
            '-' => Some(a - b),
            '*' => Some(a * b),
            '/' => Some(a / b),
            _ => None,
        };
        if let Some(v) = v {
            if v.is_finite() {
                let text = format!("{}", v);
                let text = if text.contains('.') { text } else { format!("{}.0", text) };
                return Some((start, m, text));
            }
        }
        i = j;
    }
    None
}

/// Remove `int x = 3;` lines whose name is never mentioned again.
pub fn drop_dead_locals(src: &str) -> String {
    let lines: Vec<String> = src.lines().map(|s| s.to_string()).collect();
    let mut keep = vec![true; lines.len()];
    for (i, line) in lines.iter().enumerate() {
        let Some((name, _)) = parse_simple_const(line) else {
            continue;
        };
        let mut used = false;
        for (j, other) in lines.iter().enumerate() {
            if j == i {
                continue;
            }
            if contains_word(&strip_strings(other), &name) {
                used = true;
                break;
            }
        }
        if !used {
            keep[i] = false;
        }
    }
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if keep[i] {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Drop functions that `main` cannot reach.
pub fn eliminate_dead_functions(src: &str) -> String {
    let lines: Vec<String> = src.lines().map(|s| s.to_string()).collect();
    let mut plain: Vec<String> = Vec::new();
    let mut funcs: Vec<(String, Vec<String>)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = lines[i].trim();
        let looks_fn = !t.starts_with('#')
            && !t.starts_with("//")
            && !t.starts_with("/*")
            && t.ends_with('{')
            && t.contains('(')
            && !t.starts_with("if ")
            && !t.starts_with("for ")
            && !t.starts_with("while ")
            && !t.starts_with("switch ")
            && !t.starts_with("else")
            && !t.starts_with("struct ")
            && !t.starts_with("union ")
            && !t.starts_with("enum ")
            && !t.starts_with("typedef ")
            && lines[i].starts_with(|c: char| c.is_ascii_alphabetic() || c == '_' || c == ' ')
            && lines[i].chars().next().map(|c| !c.is_whitespace()).unwrap_or(false);
        if !looks_fn {
            plain.push(lines[i].clone());
            i += 1;
            continue;
        }
        // Read the whole function body by brace depth.
        let mut depth = 0i32;
        let mut block: Vec<String> = Vec::new();
        let mut name = String::new();
        {
            let open = t.find('(').unwrap_or(0);
            let head = t[..open].trim();
            if let Some(n) = head.split_whitespace().last() {
                name = n.to_string();
            }
        }
        let mut j = i;
        loop {
            if j >= lines.len() {
                break;
            }
            let l = &lines[j];
            depth += count_char(l, '{') - count_char(l, '}');
            block.push(l.clone());
            j += 1;
            if depth <= 0 && j > i {
                break;
            }
        }
        funcs.push((name, block));
        i = j;
    }

    if funcs.is_empty() {
        return src.to_string();
    }

    let mut defined: HashSet<String> = HashSet::new();
    for (name, _) in &funcs {
        if !name.is_empty() {
            defined.insert(name.clone());
        }
    }

    // Anything referenced from the non-function region is a root.
    let mut roots: HashSet<String> = HashSet::new();
    roots.insert("main".to_string());
    let plain_text = plain.join("\n");
    for name in &defined {
        if referenced(&plain_text, name) {
            roots.insert(name.clone());
        }
    }

    let mut reachable: HashSet<String> = roots.clone();
    loop {
        let before = reachable.len();
        for (name, block) in &funcs {
            if reachable.contains(name) && name != "main" {
                reachable.insert(name.clone());
            }
            if !reachable.contains(name) {
                continue;
            }
            let body = block.join("\n");
            for other in &defined {
                if reachable.contains(other) {
                    continue;
                }
                if referenced(&body, other) {
                    reachable.insert(other.clone());
                }
            }
        }
        if reachable.len() == before {
            break;
        }
    }

    let mut out: Vec<String> = plain;
    for (name, block) in funcs {
        if reachable.contains(&name) || name.is_empty() {
            out.extend(block);
        }
    }
    out.join("\n") + "\n"
}

fn count_char(s: &str, c: char) -> i32 {
    let mut n = 0;
    let mut in_str = false;
    let mut esc = false;
    for ch in s.chars() {
        if in_str {
            if esc {
                esc = false;
            } else if ch == '\\' {
                esc = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        if ch == '"' {
            in_str = true;
        } else if ch == c {
            n += 1;
        }
    }
    n
}

fn referenced(text: &str, name: &str) -> bool {
    let code = strip_strings(text);
    let cs: Vec<char> = code.chars().collect();
    let mut i = 0;
    let nlen = name.chars().count();
    while i < cs.len() {
        if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            if i - start == nlen {
                let word: String = cs[start..i].iter().collect();
                if word == name {
                    // Must be followed by '(' to count as a call.
                    let mut k = i;
                    while k < cs.len() && cs[k] == ' ' {
                        k += 1;
                    }
                    if cs.get(k) == Some(&'(') {
                        let before = cs[..start].iter().rev().skip_while(|c| **c == ' ').next();
                        if before != Some(&'.') {
                            return true;
                        }
                    }
                }
            }
            continue;
        }
        i += 1;
    }
    false
}

/// Report which functions were dropped (for `--xyz-stats`).
pub fn dropped_functions(src_before: &str, src_after: &str) -> usize {
    let a = count_functions(src_before);
    let b = count_functions(src_after);
    a.saturating_sub(b)
}

fn count_functions(src: &str) -> usize {
    src.lines()
        .filter(|l| {
            let t = l.trim();
            t.ends_with('{')
                && t.contains('(')
                && !t.starts_with("if ")
                && !t.starts_with("for ")
                && !t.starts_with("while ")
                && !t.starts_with('#')
        })
        .count()
}

/// Unused helper retained so the module keeps a stable shape.
#[allow(dead_code)]
fn unused(_m: &HashMap<String, FnInfo>) {}
