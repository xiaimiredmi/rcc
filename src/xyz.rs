//! XYZ: a Rust-shaped language with the ceremony removed.
//!
//! The surface is deliberately one dialect only, so there is a single obvious
//! way to write anything:
//!
//!   * `fn name(a, b)` - parameter types are optional, `mut` is never needed
//!   * `let x = 5;`     - types are inferred, the semicolon is optional
//!   * `println("x = {}", x)` - no format letters, no `!`, types are tracked
//!   * `input()` / `input_int()` / `input_float()` - one call reads one line
//!   * `concat(a, b)`, `len(a)`, `parse_int(s)`
//!   * `if cond { }`, `while cond { }`, `for i in 0..n { }`, `loop { }`
//!   * no `#include`: the standard headers a program needs are added for it
//!
//! The front end lowers all of this onto the grammar rcc already compiles, in
//! memory, so the backend emits machine code directly: no temporary C file is
//! written, and no external C compiler takes part.

use std::collections::{HashMap, HashSet};

/// Lower one XYZ unit to C for the compiler, with diagnostics pointing back at
/// the .xyz file.
pub fn front_end(src: &str, file: &str) -> Result<String, String> {
    lower(src, file, true)
}

/// XYZ -> C source conversion (for `-xyz2c`): plain C a human can read.
pub fn to_c(src: &str, file: &str) -> Result<String, String> {
    lower(src, file, false)
}

/// Guess untyped parameter kinds from the argument shapes at call sites.
fn scan_param_hints(lines: &[String]) -> HashMap<String, Vec<String>> {
    let mut sigs: Vec<(String, usize)> = Vec::new();
    for l in lines {
        let t = l.trim();
        let Some(rest) = t.strip_prefix("fn ") else { continue };
        let Some(o) = rest.find('(') else { continue };
        let Some(c) = match_paren(rest, o) else { continue };
        let mut n = 0usize;
        for p in split_top(&rest[o + 1..c]) {
            let p = p.trim();
            if p.is_empty() || p == "void" {
                continue;
            }
            n += 1;
        }
        sigs.push((rest[..o].trim().to_string(), n));
    }
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for (name, arity) in &sigs {
        let mut kinds = vec![String::new(); *arity];
        for l in lines {
            let t = l.trim();
            if t.starts_with("fn ") {
                continue;
            }
            let mut rest = t;
            while let Some(pos) = rest.find(name.as_str()) {
                let after = &rest[pos + name.len()..];
                let prev_ok = rest[..pos]
                    .chars()
                    .next_back()
                    .map(|c| !c.is_ascii_alphanumeric() && c != '_')
                    .unwrap_or(true);
                if prev_ok && after.starts_with('(') {
                    if let Some(c) = match_paren(after, 0) {
                        for (i, a) in split_top(&after[1..c]).iter().enumerate() {
                            if i >= kinds.len() || !kinds[i].is_empty() {
                                continue;
                            }
                            let a = a.trim();
                            if a.starts_with('"') {
                                kinds[i] = "str".to_string();
                            } else if a.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false)
                                && a.contains('.')
                            {
                                kinds[i] = "f64".to_string();
                            }
                        }
                        rest = &after[c + 1..];
                        continue;
                    }
                }
                rest = after;
            }
        }
        out.insert(format!("fn {}", name), kinds);
    }
    out
}

/// One translation unit being lowered.
struct Tr {
    out: String,
    /// name -> "int" | "f64" | "str" | "array"
    types: HashMap<String, String>,
    need: HashSet<String>,
    depth: i32,
    funcs: Vec<FnState>,
    loop_id: usize,
    lines: Vec<String>,
    fallback_returns: Vec<usize>,
    /// "fn name" -> per-parameter kind guessed from call sites.
    param_hints: HashMap<String, Vec<String>>,
    /// "fn name" -> argument kinds seen at call sites inside this unit.
    call_kinds: HashMap<String, Vec<String>>,
    /// Problems that only show up once types are known.
    errors: Vec<String>,
    /// "fn name" -> how many parameters it declares.
    arity: HashMap<String, usize>,
}

struct FnState {
    name: String,
    ret: String,
    open_depth: i32,
    has_return: bool,
    is_main: bool,
}

/// Lower one XYZ unit to C-shaped source, held in memory.
fn lower(src: &str, file: &str, annotate: bool) -> Result<String, String> {
    // An editor may put a byte order mark in front of the first line.
    let src = src.trim_start_matches('\u{feff}');
    let lines: Vec<String> = src.lines().map(|s| s.to_string()).collect();
    let param_hints = scan_param_hints(&lines);
    let mut hints = param_hints;
    let mut conflicts: Vec<String> = Vec::new();
    let mut attempt = 0;
    // A function's parameter kinds come from the values passed at the call
    // sites, so the unit is lowered again once the call sites have been seen.
    let t = loop {
        attempt += 1;
        let mut t = Tr {
            out: String::new(),
            types: HashMap::new(),
            need: HashSet::new(),
            depth: 0,
            funcs: Vec::new(),
            loop_id: 0,
            lines: lines.clone(),
            fallback_returns: Vec::new(),
            param_hints: hints.clone(),
            call_kinds: HashMap::new(),
            errors: Vec::new(),
            arity: HashMap::new(),
        };
        t.run(file)?;
        let mut changed = false;
        let seen = t.call_kinds.clone();
        for (name, kinds) in seen {
            let entry = hints
                .entry(format!("fn {}", name))
                .or_insert_with(|| vec![String::new(); kinds.len()]);
            if entry.len() < kinds.len() {
                entry.resize(kinds.len(), String::new());
            }
            for i in 0..kinds.len() {
                if entry[i].is_empty() && !kinds[i].is_empty() {
                    entry[i] = kinds[i].clone();
                    changed = true;
                } else if !entry[i].is_empty() && !kinds[i].is_empty() && entry[i] != kinds[i] {
                    let msg = format!(
                        "fn {}: parameter '{}' is passed {} and {} at different calls",
                        name,
                        i + 1,
                        entry[i],
                        kinds[i]
                    );
                    if !conflicts.contains(&msg) {
                        conflicts.push(msg);
                    }
                }
            }
        }
        if !changed || attempt >= 3 {
            break t;
        }
    };
    if let Some(msg) = conflicts.first() {
        return Err(msg.clone());
    }
    if let Some(msg) = t.errors.first() {
        return Err(msg.clone());
    }
    let mut program = t.out;
    let mut prefix = String::from("#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n\n");
    if !t.need.is_empty() {
        let mut helpers = String::new();
        if t.need.contains("input") {
            helpers.push_str(
                "static char *__xyz_input(void) {\n\
                 \x20   char buf[1024];\n\
                 \x20   unsigned long n;\n\
                 \x20   char *r;\n\
                 \x20   fflush(stdout);\n\
                 \x20   if (!fgets(buf, 1024, stdin)) return (char *)\"\";\n\
                 \x20   n = strlen(buf);\n\
                 \x20   while (n > 0 && (buf[n - 1] == '\\n' || buf[n - 1] == '\\r')) buf[n - 1] = 0, n--;\n\
                 \x20   r = (char *)malloc(n + 1);\n\
                 \x20   if (!r) return (char *)\"\";\n\
                 \x20   memcpy(r, buf, n + 1);\n\
                 \x20   return r;\n\
                 }\n",
            );
        }
        if t.need.contains("input_int") {
            helpers.push_str(
                "static long long __xyz_input_int(void) {\n\
                 \x20   char buf[64];\n\
                 \x20   fflush(stdout);\n\
                 \x20   if (!fgets(buf, 64, stdin)) return 0;\n\
                 \x20   return strtoll(buf, 0, 10);\n\
                 }\n",
            );
        }
        if t.need.contains("input_float") {
            helpers.push_str(
                "static double __xyz_input_float(void) {\n\
                 \x20   char buf[64];\n\
                 \x20   fflush(stdout);\n\
                 \x20   if (!fgets(buf, 64, stdin)) return 0.0;\n\
                 \x20   return strtod(buf, 0);\n\
                 }\n",
            );
        }
        if t.need.contains("concat") {
            helpers.push_str(
                "static char *__xyz_concat(char *a, char *b) {\n\
                 \x20   unsigned long la = strlen(a), lb = strlen(b);\n\
                 \x20   char *r = (char *)malloc(la + lb + 1);\n\
                 \x20   if (!r) return a;\n\
                 \x20   memcpy(r, a, la);\n\
                 \x20   memcpy(r + la, b, lb + 1);\n\
                 \x20   return r;\n\
                 }\n",
            );
        }
        if t.need.contains("parse_int") {
            helpers.push_str(
                "static long long __xyz_parse_int(char *s) {\n\
                 \x20   return strtoll(s, 0, 10);\n\
                 }\n",
            );
        }
        if t.need.contains("write_file") {
            helpers.push_str(
                "static long long __xyz_write_file(char *path, char *text) {\n\
                 \x20   FILE *f = fopen(path, \"w\");\n\
                 \x20   if (!f) return 0;\n\
                 \x20   fputs(text, f);\n\
                 \x20   fclose(f);\n\
                 \x20   return 1;\n\
                 }\n",
            );
        }
        if t.need.contains("read_file") {
            helpers.push_str(
                "static char *__xyz_read_file(char *path) {\n\
                 \x20   FILE *f = fopen(path, \"r\");\n\
                 \x20   long n;\n\
                 \x20   char *r;\n\
                 \x20   unsigned long got;\n\
                 \x20   if (!f) return (char *)\"\";\n\
                 \x20   fseek(f, 0, 2);\n\
                 \x20   n = ftell(f);\n\
                 \x20   fseek(f, 0, 0);\n\
                 \x20   if (n < 0) n = 0;\n\
                 \x20   r = (char *)malloc((unsigned long)n + 1);\n\
                 \x20   if (!r) { fclose(f); return (char *)\"\"; }\n\
                 \x20   got = fread(r, 1, (unsigned long)n, f);\n\
                 \x20   r[got] = 0;\n\
                 \x20   fclose(f);\n\
                 \x20   return r;\n\
                 }\n",
            );
        }
        if t.need.contains("remove_file") {
            helpers.push_str(
                "static long long __xyz_remove_file(char *path) {\n\
                 \x20   return remove(path) == 0;\n\
                 }\n",
            );
        }
        prefix.push_str(&helpers);
    }
    if annotate {
        // Headers and helpers sit above the user's code, and the lowered unit
        // keeps one line per source line, so a diagnostic can point straight
        // back at the .xyz file the user is editing.
        prefix.push_str(&format!("#line 1 \"{}\"\n", file.replace('\\', "/")));
    }
    program = format!("{}{}", prefix, program);
    let folded = fold_constants(&program);
    let trimmed = drop_dead_locals(&folded);
    let pruned = eliminate_dead_functions(&trimmed);
    if std::env::var("RCC_XYZ_TRACE").is_ok() {
        eprintln!("--- need: {:?}", t.need);
        eprintln!("--- folded ---\n{}", folded);
        eprintln!("--- pruned ---\n{}", pruned);
    }
    Ok(pruned)
}

impl Tr {
    fn run(&mut self, file: &str) -> Result<(), String> {
        let mut i = 0;
        while i < self.lines.len() {
            let raw = self.lines[i].clone();
            let line = raw.trim_end();
            let t = line.trim_start();
            let indent = &line[..line.len() - t.len()];
            i += 1;
            if t.is_empty() {
                self.out.push('\n');
                continue;
            }
            if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
                self.out.push_str(line);
                self.out.push('\n');
                continue;
            }
            if t.starts_with('#') {
                // The unit brings its own headers, so directives are ignored.
                continue;
            }

            if let Some(rest) = t.strip_prefix("fn ") {
                let header = self.fn_header(rest, i - 1).map_err(|m| format!("{}:{}: {}", file, i, m))?;
                self.out.push_str(&format!("{}{}\n", indent, header));
                self.depth += 1;
                continue;
            }

            if let Some(head) = self.stmt(&t, indent) {
                self.out.push_str(&head);
                continue;
            }

            // Anything left is an expression statement or a C-shaped line.
            let mut l = self.rewrite_calls(&t);
            if !l.ends_with(';') && !l.ends_with('{') && !l.ends_with('}') && !l.ends_with(',') {
                l.push(';');
            }
            self.out.push_str(&format!("{}{}\n", indent, l));
        }
        // A brace that is still open at the end of the file is a mistake in the
        // source, not something to paper over.
        if self.depth != 0 {
            return Err(format!(
                "{}:{}: {} block(s) are still open, a '}}' is missing",
                file,
                self.lines.len(),
                self.depth
            ));
        }
        if !self.funcs.is_empty() {
            let f = self.funcs.last().unwrap();
            return Err(format!("{}: fn {} has no closing '}}'", file, f.name));
        }
        Ok(())
    }

    /// Handle one statement; returns the text to emit (already indented).
    fn stmt(&mut self, t: &str, indent: &str) -> Option<String> {
        // let / var
        if let Some(rest) = t.strip_prefix("let ").or_else(|| t.strip_prefix("var ")) {
            if let Ok(decl) = self.let_decl(rest) {
                return Some(format!("{}{}\n", indent, decl));
            }
        }

        // print / println
        if t.starts_with("println(") || t.starts_with("print(") {
            let nl = t.starts_with("println(");
            let open = if nl { 7 } else { 5 };
            if let Some(close) = match_paren(t, open) {
                let inner = &t[open + 1..close];
                match self.print_call(inner, nl) {
                    Ok(text) => return Some(format!("{}{}\n", indent, text)),
                    Err(_) => return None,
                }
            }
        }

        // loop
        if t == "loop {" || t == "loop" {
            self.depth += 1;
            return Some(format!("{}for (;;) {{\n", indent));
        }

        // for i in a..b
        if let Some(rest) = t.strip_prefix("for ") {
            if let Some((var, rng)) = rest.split_once(" in ") {
                self.loop_id += 1;
                let name = if var.trim() == "_" {
                    format!("__xyz_i{}", self.loop_id)
                } else {
                    var.trim().to_string()
                };
                self.types.insert(name.clone(), "int".to_string());
                let bounds = rng.trim().trim_end_matches('{').trim();
                let (a, b, incl) = if let Some((a, b)) = bounds.split_once("..=") {
                    (a.trim().to_string(), b.trim().to_string(), true)
                } else if let Some((a, b)) = bounds.split_once("..") {
                    (a.trim().to_string(), b.trim().to_string(), false)
                } else {
                    return None;
                };
                let cmp = if incl { "<=" } else { "<" };
                self.depth += 1;
                return Some(format!(
                    "{}for (long long {n} = {a}; {n} {c} {b}; {n} = {n} + 1) {{\n",
                    indent,
                    n = name,
                    a = self.expr(&a),
                    c = cmp,
                    b = self.expr(&b)
                ));
            }
        }

        // if / while / else
        for kw in ["if ", "while "] {
            if let Some(rest) = t.strip_prefix(kw) {
                let cond = rest.trim_end();
                let cond = cond.strip_suffix('{').unwrap_or(cond).trim_end();
                self.depth += 1;
                return Some(format!("{}{}({}) {{\n", indent, kw, self.expr(cond)));
            }
        }
        if let Some(rest) = t.strip_prefix("} else if ") {
            let cond = rest.trim_end();
            let cond = cond.strip_suffix('{').unwrap_or(cond).trim_end();
            return Some(format!("{}}} else if ({}) {{\n", indent, self.expr(cond)));
        }
        if t == "else {" || t == "} else {" {
            return Some(format!("{}}} else {{\n", indent));
        }

        // return
        if let Some(rest) = t.strip_prefix("return") {
            let value = rest.trim().trim_end_matches(';').trim();
            if let Some(f) = self.funcs.last_mut() {
                f.has_return = true;
            }
            if value.is_empty() {
                return Some(format!("{}return;\n", indent));
            }
            return Some(format!("{}return {};\n", indent, self.expr(value)));
        }

        // closing brace
        if t == "}" {
            if self.depth == 0 {
                return None;
            }
            let closes_fn = match self.funcs.last() {
                Some(f) => self.depth - 1 <= f.open_depth,
                None => false,
            };
            if closes_fn {
                let f = self.funcs.pop().unwrap();
                // `main` reports a status to the shell, so it always ends with an
                // explicit `return 0;` even if an earlier branch returned.
                if f.is_main {
                    self.out.push_str("    return 0;\n");
                }
                self.depth -= 1;
                return Some(format!("{}}}\n", indent));
            }
            self.depth -= 1;
            return Some(format!("{}}}\n", indent));
        }

        None
    }

    /// `fn name(params) -> T {`
    fn fn_header(&mut self, rest: &str, idx: usize) -> Result<String, String> {
        let open = rest
            .find('(')
            .ok_or_else(|| "a function needs a parameter list".to_string())?;
        let name = rest[..open].trim().to_string();
        let close = match_paren(rest, open)
            .ok_or_else(|| "unbalanced ')' in the parameter list".to_string())?;
        let after = rest[close + 1..].trim_start();
        let mut ret = String::new();
        if let Some(r) = after.strip_prefix("->") {
            let r = r.trim_start();
            let end = r.find('{').unwrap_or(r.len());
            ret = ctype(r[..end].trim());
        }
        if ret.is_empty() {
            if name == "main" {
                ret = "int".to_string();
            } else {
                ret = self.infer_return(idx);
            }
        }
        let mut params: Vec<String> = Vec::new();
        let mut idx_p: usize = 0;
        for p in split_top(&rest[open + 1..close]) {
            let p = p.trim();
            if p.is_empty() || p == "void" {
                continue;
            }
            let mut p = p.to_string();
            if let Some(x) = p.strip_prefix("mut ") {
                p = x.to_string();
            }
            match p.split_once(':') {
                Some((pn, ty)) => {
                    let kind = kind_of(ty.trim());
                    self.types.insert(pn.trim().to_string(), kind.to_string());
                    params.push(format!("{} {}", ctype(ty.trim()), pn.trim()));
                }
                None => {
                    let hint = self
                        .param_hints
                        .get(&format!("fn {}", name))
                        .and_then(|v| v.get(idx_p))
                        .cloned()
                        .unwrap_or_default();
                    let kind = if hint.is_empty() { "int" } else { hint.as_str() };
                    self.types.insert(p.clone(), kind.to_string());
                    params.push(format!("{} {}", ctype(kind), p));
                }
            }
            idx_p += 1;
        }
        let params = if params.is_empty() {
            "void".to_string()
        } else {
            params.join(", ")
        };
        self.arity.insert(name.clone(), idx_p);
        let is_main = name == "main";
        if is_main {
            ret = "int".to_string();
        }
        let ret_kind = match ret.as_str() {
            "double" | "float" => "f64",
            "char *" => "str",
            "void" => "void",
            _ => "int",
        };
        self.types.insert(format!("fn {}", name), ret_kind.to_string());
        self.funcs.push(FnState {
            name: name.clone(),
            ret: ret.clone(),
            open_depth: self.depth,
            has_return: false,
            is_main,
        });
        Ok(format!("{} {}({}) {{", ret, name, params))
    }

    /// Return type of a function with no `->`, taken from its `return` lines.
    fn infer_return(&self, idx: usize) -> String {
        let mut depth = 0i32;
        let mut j = idx;
        // Locals declared before the return decide what it returns, so the body
        // is walked with its own small type environment.
        let mut locals: HashMap<String, String> = self.types.clone();
        while j < self.lines.len() {
            let l = &self.lines[j];
            depth += count_char(l, '{') - count_char(l, '}');
            let t = l.trim();
            let body = t.trim_start_matches("let ").trim_start_matches("var ");
            if body.len() != t.len() {
                if let Some((name, value)) = body.split_once('=') {
                    let name = name.split(':').next().unwrap_or(name).trim();
                    if !name.is_empty() {
                        let kind = infer_kind(value.trim(), &locals).to_string();
                        locals.insert(name.to_string(), kind);
                    }
                }
            }
            if let Some(rest) = t.strip_prefix("return") {
                let v = rest.trim().trim_end_matches(';').trim();
                if !v.is_empty() {
                    return match infer_kind(v, &locals) {
                        "str" => "char *".to_string(),
                        "f64" => "double".to_string(),
                        _ => "long long".to_string(),
                    };
                }
            }
            if depth <= 0 && j > idx {
                break;
            }
            j += 1;
        }
        "void".to_string()
    }

    /// `let [mut] name[: T] = value`
    fn let_decl(&mut self, rest: &str) -> Result<String, String> {
        let mut s = rest.trim_start();
        for p in ["mut ", "ref "] {
            if let Some(x) = s.strip_prefix(p) {
                s = x.trim_start();
            }
        }
        let name_end = s
            .find([':', '='])
            .ok_or_else(|| "a declaration needs `name = value`".to_string())?;
        let name = s[..name_end].trim().to_string();
        let mut tail = &s[name_end..];
        let mut declared: Option<String> = None;
        if let Some(x) = tail.strip_prefix(':') {
            let eq = x
                .find('=')
                .ok_or_else(|| "a typed declaration needs `= value`".to_string())?;
            declared = Some(ctype(x[..eq].trim()));
            tail = &x[eq..];
        }
        let value = tail
            .strip_prefix('=')
            .ok_or_else(|| "a declaration needs `= value`".to_string())?
            .trim()
            .trim_end_matches(';')
            .trim();
        let kind = if declared.is_some() {
            kind_of(tail.trim_start_matches('=').trim().trim_end_matches(';').trim())
        } else {
            infer_kind(value, &self.types)
        };
        // Arrays are given their natural C shape.
        if kind == "array" {
            let inner = value.trim().trim_start_matches('[').trim_end_matches(']');
            let elem_kind = infer_kind(
                inner.split(',').next().unwrap_or("0").trim(),
                &self.types,
            );
            let elem = if elem_kind == "f64" {
                "double"
            } else if elem_kind == "str" {
                "char *"
            } else {
                "long long"
            };
            self.types.insert(name.clone(), format!("array:{}", elem));
            return Ok(format!("{} {}[] = {{{}}};", elem, name, self.expr(inner)));
        }
        let cty = match declared {
            Some(c) => c,
            None => match kind {
                "str" => "char *".to_string(),
                "f64" => "double".to_string(),
                _ => "long long".to_string(),
            },
        };
        self.types.insert(name.clone(), kind.to_string());
        Ok(format!("{} {} = {};", cty, name, self.expr(value)))
    }

    /// `println(...)` with types resolved from the tracked variables.
    fn print_call(&mut self, inner: &str, newline: bool) -> Result<String, String> {
        let args = split_top(inner);
        let mut fmt = String::new();
        let mut out_args: Vec<String> = Vec::new();

        if let Some(first) = args.first() {
            let f = first.trim();
            if f.starts_with('"') {
                let lit = unquote(f);
                let rest = &args[1..];
                if lit.contains('{') {
                    let mut ai = 0usize;
                    let cs: Vec<char> = lit.chars().collect();
                    let mut k = 0;
                    while k < cs.len() {
                        if cs[k] == '{' {
                            if k + 1 < cs.len() && cs[k + 1] == '{' {
                                fmt.push('{');
                                k += 2;
                                continue;
                            }
                            let mut e = k + 1;
                            while e < cs.len() && cs[e] != '}' {
                                e += 1;
                            }
                            let spec: String = cs[k + 1..e.min(cs.len())].iter().collect();
                            let arg = rest.get(ai).map(|s| s.trim().to_string()).unwrap_or_default();
                            ai += 1;
                            if let Some(p) = spec.strip_prefix(':') {
                                if let Some(prec) = p.strip_prefix('.') {
                                    let digits: String =
                                        prec.chars().take_while(|c| c.is_ascii_digit()).collect();
                                    let digits = if digits.is_empty() { "2".to_string() } else { digits };
                                    fmt.push_str(&format!("%.{}f", digits));
                                } else if p.starts_with('x') {
                                    fmt.push_str("%llx");
                                } else {
                                    fmt.push_str(&self.conv_for(&arg));
                                }
                            } else {
                                let c = self.conv_for(&arg);
                                fmt.push_str(&c);
                            }
                            if !arg.is_empty() {
                                out_args.push(self.arg_out(&arg));
                            }
                            k = e + 1;
                            continue;
                        }
                        if cs[k] == '}' && k + 1 < cs.len() && cs[k + 1] == '}' {
                            fmt.push('}');
                            k += 2;
                            continue;
                        }
                        if cs[k] == '%' {
                            // A literal percent must survive printf.
                            fmt.push_str("%%");
                        } else {
                            fmt.push(cs[k]);
                        }
                        k += 1;
                    }
                    // Placeholders beyond the supplied arguments print nothing.
                    for extra in rest.iter().skip(ai) {
                        let a = extra.trim();
                        if a.is_empty() {
                            continue;
                        }
                        fmt.push_str(&self.conv_for(a));
                        out_args.push(self.arg_out(a));
                    }
                } else {
                    fmt.push_str(&lit.replace('%', "%%"));
                    for a in rest {
                        let a = a.trim();
                        if a.is_empty() {
                            continue;
                        }
                        fmt.push(' ');
                        fmt.push_str(&self.conv_for(a));
                        out_args.push(self.arg_out(a));
                    }
                }
            } else {
                let mut first_out = true;
                for a in &args {
                    let a = a.trim();
                    if a.is_empty() {
                        continue;
                    }
                    if !first_out {
                        fmt.push(' ');
                    }
                    first_out = false;
                    fmt.push_str(&self.conv_for(a));
                    out_args.push(self.arg_out(a));
                }
            }
        }
        if newline && !fmt.ends_with("\\n") {
            fmt.push_str("\\n");
        }
        let mut call = format!("printf(\"{}\"", fmt);
        for a in &out_args {
            call.push_str(", ");
            call.push_str(a);
        }
        call.push_str(");");
        Ok(call)
    }

    /// The conversion that matches an argument's tracked type.
    fn conv_for(&self, arg: &str) -> String {
        match infer_kind(arg, &self.types) {
            "str" => "%s".to_string(),
            "f64" => "%g".to_string(),
            "char" => "%c".to_string(),
            _ => "%lld".to_string(),
        }
    }

    /// An argument in the exact width its conversion expects, so a folded
    /// constant cannot reach `%lld` as a plain `int`.
    fn arg_out(&mut self, a: &str) -> String {
        let e = self.expr(a);
        if self.conv_for(a) != "%lld" || e.contains("long long") || e.contains("double") {
            return e;
        }
        format!("(long long)({})", e)
    }

    /// Rewrite the builtin calls inside an expression.
    fn expr(&mut self, e: &str) -> String {
        let mut s = e.to_string();
        // Length of an array or a string.
        while let Some(pos) = s.find("len(") {
            let boundary = pos == 0
                || !s[..pos]
                    .chars()
                    .last()
                    .map(|c| c.is_ascii_alphanumeric() || c == '_')
                    .unwrap_or(false);
            if !boundary {
                break;
            }
            let Some(close) = match_paren(&s, pos + 3) else { break };
            let arg = s[pos + 4..close].trim().to_string();
            let repl = match self.types.get(&arg) {
                Some(t) if t.starts_with("array:") => {
                    format!("(long long)(sizeof({0}) / sizeof({0}[0]))", arg)
                }
                Some(t) if t == "str" => format!("(long long)strlen({})", arg),
                _ => {
                    if arg.starts_with('"') {
                        format!("(long long)strlen({})", arg)
                    } else {
                        format!("(long long)(sizeof({0}) / sizeof({0}[0]))", arg)
                    }
                }
            };
            s = format!("{}{}{}", &s[..pos], repl, &s[close + 1..]);
            if !s.contains("len(") {
                break;
            }
        }
        s = self.fix_str_compare(&s);
        self.check_str_plus(&s);
        s = self.rewrite_calls(&s);
        s
    }

    /// XYZ compares strings by value. Comparing two pointers would read as a
    /// correct program and return the wrong answer, so `a == b` on two strings
    /// is emitted as a comparison of their contents.
    fn fix_str_compare(&self, e: &str) -> String {
        let mut out = String::new();
        for (piece, sep) in top_pieces(e) {
            out.push_str(&self.fix_one_compare(&piece));
            out.push_str(&sep);
        }
        out
    }

    fn fix_one_compare(&self, p: &str) -> String {
        let t = p.trim();
        if t.is_empty() {
            return p.to_string();
        }
        if t.starts_with('(') && match_paren(t, 0) == Some(t.len() - 1) {
            return format!("({})", self.fix_one_compare(&t[1..t.len() - 1]));
        }
        let cs: Vec<char> = t.chars().collect();
        let mut in_str = false;
        let mut esc = false;
        let mut depth = 0i32;
        let mut found: Option<(usize, &'static str)> = None;
        let mut i = 0usize;
        while i + 1 < cs.len() {
            let c = cs[i];
            if in_str {
                if esc {
                    esc = false;
                } else if c == '\\' {
                    esc = true;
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
            if c == '(' || c == '[' {
                depth += 1;
            } else if c == ')' || c == ']' {
                depth -= 1;
            }
            if depth == 0 && (c == '=' || c == '!') && cs[i + 1] == '=' {
                let prev = if i > 0 { Some(cs[i - 1]) } else { None };
                if matches!(prev, Some('<') | Some('>') | Some('=') | Some('!')) {
                    i += 1;
                    continue;
                }
                if found.is_some() {
                    return p.to_string();
                }
                found = Some((i, if c == '=' { "==" } else { "!=" }));
                i += 2;
                continue;
            }
            i += 1;
        }
        let Some((pos, op)) = found else {
            return p.to_string();
        };
        let lhs: String = cs[..pos].iter().collect();
        let rhs: String = cs[pos + 2..].iter().collect();
        if infer_kind(&lhs, &self.types) != "str" || infer_kind(&rhs, &self.types) != "str" {
            return p.to_string();
        }
        let tail = if op == "==" { "== 0" } else { "!= 0" };
        format!("strcmp({}, {}) {}", lhs.trim(), rhs.trim(), tail)
    }

    /// `"a" + b` has no meaning in C, so it is refused instead of producing a
    /// pointer that points somewhere random.
    fn check_str_plus(&mut self, e: &str) {
        for (piece, _) in top_pieces(e) {
            let parts = split_top_char(&piece, '+');
            if parts.len() < 2 {
                continue;
            }
            for w in parts.windows(2) {
                let a = infer_kind(&w[0], &self.types);
                let b = infer_kind(&w[1], &self.types);
                if a == "str" || b == "str" {
                    let msg = "`+` cannot join strings in XYZ; use concat(a, b)".to_string();
                    if !self.errors.contains(&msg) {
                        self.errors.push(msg);
                    }
                }
            }
        }
    }

    /// Builtins that are plain function calls in the generated C.
    fn rewrite_calls(&mut self, code: &str) -> String {
        self.record_calls(code);
        let mut used: HashSet<&'static str> = HashSet::new();
        let s = map_code(code, |seg| {
            let mut s = seg.to_string();
            for (from, to, need) in [
                ("input_int(", "__xyz_input_int(", "input_int"),
                ("input_float(", "__xyz_input_float(", "input_float"),
                ("input_line(", "__xyz_input(", "input"),
                ("input(", "__xyz_input(", "input"),
                ("parse_int(", "__xyz_parse_int(", "parse_int"),
                ("concat(", "__xyz_concat(", "concat"),
                ("write_file(", "__xyz_write_file(", "write_file"),
                ("read_file(", "__xyz_read_file(", "read_file"),
                ("remove_file(", "__xyz_remove_file(", "remove_file"),
            ] {
                let mut search_from = 0usize;
                loop {
                    let Some(rel) = s[search_from..].find(from) else { break };
                    let pos = search_from + rel;
                    let boundary = pos == 0
                        || !s[..pos]
                            .chars()
                            .last()
                            .map(|c| c.is_ascii_alphanumeric() || c == '_')
                            .unwrap_or(false);
                    if boundary {
                        s.replace_range(pos..pos + from.len(), to);
                        used.insert(need);
                        search_from = pos + to.len();
                    } else {
                        search_from = pos + from.len();
                    }
                }
            }
            s
        });
        for n in used {
            self.need.insert(n.to_string());
        }
        s
    }

    /// Remember the argument kinds passed to user functions, so untyped
    /// parameters can be given the type the call sites actually use.
    fn record_calls(&mut self, code: &str) {
        let mut scan = 0usize;
        while let Some(rel) = code[scan..].find('(') {
            let pos = scan + rel;
            let head = code[..pos].trim_end();
            let start = head
                .rfind(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .map(|i| i + 1)
                .unwrap_or(0);
            let name = head[start..].trim();
            let is_user = !name.is_empty()
                && self.types.contains_key(&format!("fn {}", name))
                && !matches!(name, "len");
            if !is_user {
                scan = pos + 1;
                continue;
            }
            let Some(close) = match_paren(code, pos) else {
                scan = pos + 1;
                continue;
            };
            let args = split_top(&code[pos + 1..close]);
            let given = args.iter().filter(|a| !a.trim().is_empty()).count();
            let kinds: Vec<String> = args
                .iter()
                .map(|a| infer_kind(a, &self.types).to_string())
                .collect();
            if let Some(want) = self.arity.get(name) {
                if given != *want {
                    let msg = format!(
                        "fn {} takes {} argument{} but is called with {}",
                        name,
                        want,
                        if *want == 1 { "" } else { "s" },
                        given
                    );
                    if !self.errors.contains(&msg) {
                        self.errors.push(msg);
                    }
                    scan = close + 1;
                    continue;
                }
            }
            let entry = self
                .call_kinds
                .entry(name.to_string())
                .or_insert_with(Vec::new);
            if entry.is_empty() {
                *entry = kinds;
            } else {
                for i in 0..kinds.len().min(entry.len()) {
                    if entry[i] == "int" && kinds[i] != "int" {
                        entry[i] = kinds[i].clone();
                    }
                }
            }
            scan = close + 1;
        }
    }
}

/// Map an XYZ type spelling onto a C type.
pub fn ctype(t: &str) -> String {
    match t.trim() {
        "i8" | "signed char" => "signed char".to_string(),
        "i16" | "short" => "short".to_string(),
        "i32" | "int" => "int".to_string(),
        "i64" => "long long".to_string(),
        "u8" => "unsigned char".to_string(),
        "u16" => "unsigned short".to_string(),
        "u32" => "unsigned".to_string(),
        "u64" => "unsigned long long".to_string(),
        "usize" => "unsigned long".to_string(),
        "isize" => "long".to_string(),
        "f32" | "float" => "float".to_string(),
        "f64" | "double" => "double".to_string(),
        "bool" => "int".to_string(),
        "char" => "char".to_string(),
        "str" | "string" | "String" => "char *".to_string(),
        "void" | "()" => "void".to_string(),
        other => other.to_string(),
    }
}

/// Coarse kind used for printing and inference.
fn kind_of(t: &str) -> &'static str {
    match t.trim() {
        "str" | "string" | "String" => "str",
        "f32" | "f64" | "float" | "double" => "f64",
        "char" => "char",
        _ => "int",
    }
}

/// Best-effort kind of a value expression.
fn infer_kind(e: &str, types: &HashMap<String, String>) -> &'static str {
    let s = e.trim().trim_start_matches('(').trim();
    if s.starts_with('"') {
        return "str";
    }
    if s.starts_with('[') {
        return "array";
    }
    if s.starts_with('\'') && s.matches('\'').count() >= 2 {
        return "char";
    }
    for (prefix, kind) in [
        ("input_line(", "str"),
        ("input(", "str"),
        ("concat(", "str"),
        ("input_float(", "f64"),
        ("return \"", "str"),
        ("input_int(", "int"),
        ("parse_int(", "int"),
        ("len(", "int"),
        ("read_file(", "str"),
        ("write_file(", "int"),
        ("remove_file(", "int"),
    ] {
        if s.starts_with(prefix) {
            return kind;
        }
    }
    // A call to a function whose return type is known keeps that kind.
    if let Some(pos) = s.find('(') {
        let head = s[..pos].trim();
        if !head.is_empty()
            && head.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !head.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true)
        {
            if let Some(k) = types.get(&format!("fn {}", head)) {
                return match k.as_str() {
                    "f64" => "f64",
                    "str" => "str",
                    "void" => "void",
                    _ => "int",
                };
            }
        }
    }
    // A tracked variable used on its own keeps its type.
    let bare = s.trim_end_matches(')').trim();
    if let Some(k) = types.get(bare) {
        if k == "f64" || k == "str" {
            return match k.as_str() {
                "f64" => "f64",
                "str" => "str",
                _ => "int",
            };
        }
    }
    // Float literals, or any tracked float variable taking part.
    let mut in_str = false;
    let mut esc = false;
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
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
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let word: String = cs[start..i].iter().collect();
            if types.get(&word).map(|k| k == "f64").unwrap_or(false) {
                return "f64";
            }
            continue;
        }
        if c == '.' && i + 1 < cs.len() && cs[i + 1].is_ascii_digit() {
            return "f64";
        }
        i += 1;
    }
    if s.ends_with("f64") || s.ends_with("f32") {
        return "f64";
    }
    "int"
}

fn unquote(s: &str) -> String {
    let t = s.trim();
    let start = match t.find('"') {
        Some(i) => i + 1,
        None => return t.to_string(),
    };
    let mut out = String::new();
    let cs: Vec<char> = t.chars().collect();
    let mut i = start;
    while i < cs.len() {
        let c = cs[i];
        if c == '\\' && i + 1 < cs.len() {
            out.push(c);
            out.push(cs[i + 1]);
            i += 2;
            continue;
        }
        if c == '"' {
            break;
        }
        out.push(c);
        i += 1;
    }
    out
}

// ---------------------------------------------------------------------------
// C -> XYZ conversion
// ---------------------------------------------------------------------------

/// Rewrite C source into XYZ source (`-c2xyz`).
///
/// XYZ is a smaller language than C, so a C file that uses something XYZ has no
/// spelling for is refused instead of being rewritten into something that would
/// no longer mean the same thing.
pub fn from_c(src: &str, file: &str) -> Result<String, String> {
    let unsupported = [
        "struct ",
        "union ",
        "enum ",
        "typedef ",
        "#define",
        "#pragma",
        "switch ",
        "goto ",
        "extern ",
        "static ",
        "->",
    ];
    for (i, raw) in src.lines().enumerate() {
        let t = raw.trim();
        if t.is_empty() || t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
            continue;
        }
        for k in unsupported {
            if t.contains(k) {
                return Err(format!(
                    "{}, line {}: -c2xyz cannot express `{}` in XYZ",
                    file,
                    i + 1,
                    k.trim()
                ));
            }
        }
        let no_and = t.replace("&&", " ");
        if no_and.contains('&') {
            return Err(format!(
                "{}, line {}: -c2xyz cannot express `&` in XYZ",
                file,
                i + 1
            ));
        }
        if !t.starts_with('#') && t.contains('[') {
            return Err(format!(
                "{}, line {}: -c2xyz cannot express `[` in XYZ",
                file,
                i + 1
            ));
        }
        if let Some(b) = t.find('{') {
            let tail = t[b + 1..].trim();
            if !tail.is_empty() && !tail.starts_with('}') {
                return Err(format!(
                    "{}, line {}: -c2xyz needs one statement per line",
                    file,
                    i + 1
                ));
            }
        }
    }
    let mut out = String::new();
    for (n, raw) in src.lines().enumerate() {
        let line = raw.trim_end();
        let t = line.trim_start();
        let indent = &line[..line.len() - t.len()];
        if t.is_empty() {
            out.push('\n');
            continue;
        }
        if t.starts_with("#include") {
            // XYZ brings its own headers, so includes have nothing to do.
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
        if let Some(head) = c_decl_to_xyz(t) {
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
        let _ = n;
        let _ = file;
        out.push_str(line);
        out.push('\n');
    }
    Ok(out)
}

/// `int f(int a, char *s) {` -> `fn f(a, s) -> i64 {`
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
    if ret_parts.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let ret: String = ret_parts.into_iter().rev().collect::<Vec<_>>().join(" ");
    let params = &t[open + 1..close];
    let mut names: Vec<String> = Vec::new();
    for p in split_top(params) {
        let p = p.trim();
        if p.is_empty() || p == "void" {
            continue;
        }
        let cleaned = p.replace('*', " ");
        let toks: Vec<&str> = cleaned.split_whitespace().collect();
        if toks.len() < 2 {
            continue;
        }
        names.push(toks[toks.len() - 1].to_string());
    }
    let arrow = match ret.trim() {
        "void" | "int" => String::new(),
        other => format!(" -> {}", xyz_type(other)),
    };
    Some(format!("fn {}({}){} {{", name, names.join(", "), arrow))
}

fn xyz_type(t: &str) -> String {
    match t.trim() {
        "int" | "long long" | "long" | "unsigned" | "unsigned long" | "unsigned long long" => "i64".to_string(),
        "short" => "i16".to_string(),
        "char" | "signed char" => "i8".to_string(),
        "unsigned char" => "u8".to_string(),
        "double" | "float" => "f64".to_string(),
        "char *" => "str".to_string(),
        "void" => "()".to_string(),
        other => other.to_string(),
    }
}

/// `int x = 5;` -> `let x = 5;`
fn c_decl_to_xyz(t: &str) -> Option<String> {
    let eq = t.find('=')?;
    if !t.ends_with(';') || t[eq..].starts_with("==") {
        return None;
    }
    let head = t[..eq].trim();
    let toks: Vec<&str> = head.split_whitespace().collect();
    if toks.len() < 2 {
        return None;
    }
    let name = toks[toks.len() - 1];
    if name.contains('(') || name.contains('[') || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let ty = toks[..toks.len() - 1].join(" ");
    if !matches!(
        ty.as_str(),
        "int" | "long" | "long long" | "short" | "char" | "double" | "float" | "unsigned"
            | "unsigned int" | "unsigned char" | "unsigned short" | "unsigned long" | "signed char"
    ) {
        return None;
    }
    let value = t[eq + 1..].trim_end_matches(';').trim();
    Some(format!("let {} = {};", name, value))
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
    let (decl, start) = parts[0].trim().split_once('=')?;
    let var = decl.split_whitespace().last()?.to_string();
    let step = parts[2].replace(" ", "");
    if step != format!("{}={}+1", var, var) && step != format!("{}++", var) {
        return None;
    }
    let cond = parts[1].trim();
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
    let (open, newline) = if t.starts_with("printf(") {
        (6, true)
    } else if t.starts_with("fprintf(stderr,") {
        (15, true)
    } else {
        return None;
    };
    let close = match_paren(t, open)?;
    let args = split_top(t[open + 1..close].trim());
    if args.is_empty() {
        return None;
    }
    let raw_fmt = args[0].trim();
    if !raw_fmt.starts_with('"') {
        return None;
    }
    let mut fmt = unquote(raw_fmt);
    let mut newline = newline;
    if let Some(stripped) = fmt.strip_suffix("\\n") {
        fmt = stripped.to_string();
        newline = true;
    }
    // C conversion letters become `{}` placeholders.
    let mut converted = String::new();
    let cs: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '%' && i + 1 < cs.len() {
            let mut j = i + 1;
            let mut prec = String::new();
            if cs[j] == '.' {
                j += 1;
                while j < cs.len() && cs[j].is_ascii_digit() {
                    prec.push(cs[j]);
                    j += 1;
                }
                while j < cs.len() && matches!(cs[j], 'l' | 'h' | 'z' | 'L') {
                    j += 1;
                }
            } else if matches!(cs[j], 'l' | 'h' | 'z' | 'L') {
                while j < cs.len() && matches!(cs[j], 'l' | 'h' | 'z' | 'L') {
                    j += 1;
                }
            }
            if j < cs.len() {
                let conv = cs[j];
                if prec.is_empty() {
                    converted.push_str("{}");
                } else {
                    converted.push_str(&format!("{{:.{}}}", prec));
                }
                let _ = conv;
                i = j + 1;
                continue;
            }
        }
        if cs[i] == '\\' && i + 1 < cs.len() {
            converted.push(cs[i]);
            converted.push(cs[i + 1]);
            i += 2;
            continue;
        }
        converted.push(cs[i]);
        i += 1;
    }
    let mac = if newline { "println" } else { "print" };
    let mut s = format!("{}!(\"{}\"", mac, converted);
    // The macro form is accepted with `!`; drop it for the plain function form.
    s = s.replacen("!", "", 1);
    for a in &args[1..] {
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
// shared helpers
// ---------------------------------------------------------------------------

/// Byte offset of the `)` that closes the `(` at byte offset `open`.
fn match_paren(s: &str, open: usize) -> Option<usize> {
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, c) in s.char_indices() {
        if i < open {
            continue;
        }
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match c {
            '"' => in_str = true,
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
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
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' => {
                depth -= 1;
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

/// Split on top-level `&&` / `||`, keeping the operator that followed each piece.
fn top_pieces(e: &str) -> Vec<(String, String)> {
    let cs: Vec<char> = e.chars().collect();
    let mut out: Vec<(String, String)> = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut esc = false;
    let mut depth = 0i32;
    let mut i = 0usize;
    while i < cs.len() {
        let c = cs[i];
        if in_str {
            cur.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            cur.push(c);
            i += 1;
            continue;
        }
        match c {
            '(' | '[' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            '&' if depth == 0 && i + 1 < cs.len() && cs[i + 1] == '&' => {
                out.push((cur.clone(), "&&".to_string()));
                cur.clear();
                i += 2;
                continue;
            }
            '|' if depth == 0 && i + 1 < cs.len() && cs[i + 1] == '|' => {
                out.push((cur.clone(), "||".to_string()));
                cur.clear();
                i += 2;
                continue;
            }
            _ => cur.push(c),
        }
        i += 1;
    }
    out.push((cur, String::new()));
    out
}

/// Split on a single-character operator at the top level.
fn split_top_char(s: &str, sep: char) -> Vec<String> {
    let cs: Vec<char> = s.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_str = false;
    let mut esc = false;
    let mut depth = 0i32;
    let mut i = 0usize;
    while i < cs.len() {
        let c = cs[i];
        if in_str {
            cur.push(c);
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            cur.push(c);
            i += 1;
            continue;
        }
        match c {
            '(' | '[' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' => {
                depth -= 1;
                cur.push(c);
            }
            _ if c == sep && depth == 0 && cs.get(i + 1) != Some(&sep) => {
                out.push(cur.clone());
                cur.clear();
            }
            _ => cur.push(c),
        }
        i += 1;
    }
    out.push(cur);
    out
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

fn strip_strings(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i] == '"' {
            i += 1;
            while i < cs.len() {
                if cs[i] == '\\' && i + 1 < cs.len() {
                    i += 2;
                    continue;
                }
                if cs[i] == '"' {
                    i += 1;
                    break;
                }
                i += 1;
            }
            out.push(' ');
            continue;
        }
        out.push(cs[i]);
        i += 1;
    }
    out
}

fn map_code(line: &str, mut f: impl FnMut(&str) -> String) -> String {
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

fn const_pass(src: &str) -> String {
    let mut lines: Vec<String> = src.lines().map(fold_line).collect();
    let mut depth = 0i32;
    let mut depths: Vec<i32> = Vec::with_capacity(lines.len());
    for l in &lines {
        depths.push(depth);
        depth += count_char(l, '{') - count_char(l, '}');
    }
    let params = collect_params(&lines);
    let mut ok: Vec<(usize, String, String, i32)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some((name, value)) = parse_simple_const(line) else {
            continue;
        };
        if params.contains(&name) {
            continue;
        }
        let d = depths[i];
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
        let consts: Vec<(String, String)> = ok.iter().map(|(_, n, v, _)| (n.clone(), v.clone())).collect();
        let decls: HashSet<usize> = ok.iter().map(|(i, _, _, _)| *i).collect();
        for (j, line) in lines.iter_mut().enumerate() {
            if decls.contains(&j) {
                continue;
            }
            let skip = declared_on_line(line);
            *line = propagate_line(line, &consts, &skip);
        }
        lines = lines.into_iter().map(|l| fold_line(&l)).collect();
    }
    let mut out = String::new();
    for l in lines {
        out.push_str(&l);
        out.push('\n');
    }
    out
}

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
        let Some(open) = t.find('(') else { continue };
        let Some(close) = match_paren(t, open) else { continue };
        for p in split_top(&t[open + 1..close]) {
            if let Some(last) = p.split_whitespace().last() {
                let name = last.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
                if !name.is_empty() {
                    set.insert(name.to_string());
                }
            }
        }
    }
    set
}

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

fn is_literal(s: &str) -> bool {
    let body = s.trim_start_matches('-');
    if body.is_empty() {
        return false;
    }
    if body.starts_with("0x") || body.starts_with("0X") {
        return body[2..].chars().all(|c| c.is_ascii_hexdigit()) && body.len() > 2;
    }
    let mut digits = 0;
    let mut dots = 0;
    for c in body.chars() {
        if c.is_ascii_digit() {
            digits += 1;
        } else if c == '.' {
            dots += 1;
        } else if matches!(c, 'f' | 'F' | 'u' | 'U' | 'l' | 'L') {
            // suffix
        } else {
            return false;
        }
    }
    digits > 0 && dots <= 1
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
                    let nx = cs.get(k + 1).copied();
                    if nc == '=' && nx != Some('=') {
                        return true;
                    }
                    if matches!(nc, '+' | '-' | '*' | '/' | '%' | '&' | '|') && nx == Some('=') {
                        return true;
                    }
                    if (nc == '+' || nc == '-') && nx == Some(nc) {
                        return true;
                    }
                }
            }
            continue;
        }
        i += 1;
    }
    false
}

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

fn declared_on_line(line: &str) -> HashSet<String> {
    let mut set = HashSet::new();
    let t = line.trim();
    if t.ends_with('{') && t.contains('(') && !t.starts_with("if ") && !t.starts_with("for ") && !t.starts_with("while ") {
        for word in words_of(t) {
            set.insert(word);
        }
        return set;
    }
    for ty in [
        "int", "long long", "long", "short", "char", "double", "float", "unsigned", "auto", "let", "var",
    ] {
        if let Some(rest) = t.strip_prefix(ty) {
            let rest = rest.trim_start();
            if let Some(end) = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                let name = &rest[..end];
                if !name.is_empty() {
                    set.insert(name.to_string());
                }
            }
        }
    }
    set
}

fn words_of(s: &str) -> Vec<String> {
    let cs: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(cs[start..i].iter().collect());
            continue;
        }
        i += 1;
    }
    out
}

fn propagate_line(line: &str, consts: &[(String, String)], skip: &HashSet<String>) -> String {
    if consts.is_empty() {
        return line.to_string();
    }
    map_code(line, |code| {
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
    map_code(line, |code| {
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

/// Remove `long long x = 3;` lines whose name is never mentioned again.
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
            && lines[i].chars().next().map(|c| !c.is_whitespace()).unwrap_or(false);
        if !looks_fn {
            plain.push(lines[i].clone());
            i += 1;
            continue;
        }
        let mut depth = 0i32;
        let mut block: Vec<String> = Vec::new();
        let open = t.find('(').unwrap_or(0);
        let name = t[..open]
            .split_whitespace()
            .last()
            .unwrap_or("")
            .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .to_string();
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
    let mut reachable: HashSet<String> = HashSet::new();
    reachable.insert("main".to_string());
    if let Some((_, main_block)) = funcs.iter().find(|(n, _)| n == "main") {
        let body = main_block.join("\n");
        for name in &defined {
            if referenced(&body, name) {
                reachable.insert(name.clone());
            }
        }
    }
    loop {
        let before = reachable.len();
        for (name, block) in &funcs {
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

fn referenced(text: &str, name: &str) -> bool {
    let code = strip_strings(text);
    let cs: Vec<char> = code.chars().collect();
    let nlen = name.chars().count();
    let mut i = 0;
    while i < cs.len() {
        if cs[i].is_ascii_alphabetic() || cs[i] == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            if i - start == nlen {
                let word: String = cs[start..i].iter().collect();
                if word == name {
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
