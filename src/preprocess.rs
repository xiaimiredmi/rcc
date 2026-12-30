// Preprocessor: handles the #include / #define / #if family and expands macros.
// Supports object-like macros, function-like macros, #if/#ifdef/#ifndef/#elif/#else/#endif, and defined().

use crate::lexer::{tokenize, TokKind, Token};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct Macro {
    pub params: Option<Vec<String>>,
    pub body: Vec<Token>,
    pub variadic: bool,
}

struct Cond {
    parent: bool,
    cur: bool,
    taken: bool,
}

pub struct Preprocessor {
    pub macros: HashMap<String, Macro>,
    include_dirs: Vec<PathBuf>,
    out: Vec<Token>,
    // The include recursion guard stack is separate from the macro expansion active stack, to avoid LIFO pop misalignment.
    active: Vec<String>,
    macro_active: Vec<String>,
    depth_guard: usize,
    pub warnings: Vec<String>,
    pub included: Vec<String>,
    once_files: Vec<String>,
    cur_file: String,
    base_file: String,
    counter: u32,
    date_str: String,
    time_str: String,
    /// Logical line offset from a `#line N` directive (logical = physical + offset).
    line_offset: i64,
    /// Logical file name from `#line N "file"`; None means the physical file.
    line_file: Option<String>,
}

impl Preprocessor {
    pub fn new(include_dirs: Vec<PathBuf>) -> Self {
        let (date_str, time_str) = current_date_time();
        Preprocessor {
            macros: HashMap::new(),
            include_dirs,
            out: Vec::new(),
            active: Vec::new(),
            macro_active: Vec::new(),
            depth_guard: 0,
            warnings: Vec::new(),
            included: Vec::new(),
            once_files: Vec::new(),
            cur_file: String::new(),
            base_file: String::new(),
            counter: 0,
            date_str,
            time_str,
            line_offset: 0,
            line_file: None,
        }
    }

    /// Define an object-like macro from the command line (-D)
    pub fn define(&mut self, name: &str, val: &str) {
        let mut body = tokenize(val, "<command-line>").unwrap_or_default();
        if body
            .last()
            .map(|t| t.kind == TokKind::Eof)
            .unwrap_or(false)
        {
            body.pop();
        }
        self.macros.insert(
            name.to_string(),
            Macro {
                params: None,
                body,
                variadic: false,
            },
        );
    }

    pub fn undef(&mut self, name: &str) {
        self.macros.remove(name);
    }

    pub fn preprocess(&mut self, path: &Path) -> Result<Vec<Token>, String> {
        let toks = self.load(path)?;
        self.base_file = path.display().to_string();
        self.cur_file = self.base_file.clone();
        self.line_offset = 0;
        self.line_file = None;
        let dir = path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."));
        self.run(toks, dir)?;
        let mut res = std::mem::take(&mut self.out);
        if let Some(last) = res.last() {
            if last.kind != TokKind::Eof {
                let line = last.line;
                res.push(Token::eof(line));
            }
        } else {
            res.push(Token::eof(0));
        }
        Ok(res)
    }

    /// Preprocess a chunk of in-memory source directly (used by the built-in runtime)
    pub fn preprocess_str(&mut self, src: &str, name: &str) -> Result<Vec<Token>, String> {
        let toks = tokenize(src, name)?;
        self.base_file = name.to_string();
        self.cur_file = self.base_file.clone();
        self.line_offset = 0;
        self.line_file = None;
        self.run(toks, PathBuf::from("."))?;
        let mut res = std::mem::take(&mut self.out);
        if let Some(last) = res.last() {
            if last.kind != TokKind::Eof {
                let line = last.line;
                res.push(Token::eof(line));
            }
        } else {
            res.push(Token::eof(0));
        }
        Ok(res)
    }

    fn load(&self, path: &Path) -> Result<Vec<Token>, String> {
        let src = fs::read_to_string(path)
            .map_err(|e| format!("cannot read '{}': {}", path.display(), crate::io_text(&e)))?;
        tokenize(&src, &path.display().to_string())
    }

    /// Detect the header include-guard macro (`#ifndef G` or `#if !defined(G)`); returns None when there is no guard.
    fn file_guard(&self, path: &Path) -> Option<String> {
        let src = fs::read_to_string(path).ok()?;
        let toks = tokenize(&src, "<guard>").ok()?;
        detect_guard(&toks)
    }

    /// True when the file carries a `#pragma once` directive.
    fn detect_pragma_once(&self, path: &Path) -> bool {
        let src = match fs::read_to_string(path) {
            Ok(s) => s,
            Err(_) => return false,
        };
        let toks = match tokenize(&src, "<once>") {
            Ok(t) => t,
            Err(_) => return false,
        };
        let mut i = 0;
        while i + 2 < toks.len() {
            if toks[i].kind == TokKind::Punct
                && toks[i].text == "#"
                && toks[i + 1].is_ident()
                && toks[i + 1].text == "pragma"
                && toks[i + 2].is_ident()
                && toks[i + 2].text == "once"
            {
                return true;
            }
            i += 1;
        }
        false
    }

    fn resolve_include(&self, name: &str, quoted: bool, cur: &Path) -> Option<PathBuf> {
        if quoted {
            let p = cur.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
        for d in &self.include_dirs {
            let p = d.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
        None
    }

    fn run(&mut self, toks: Vec<Token>, dir: PathBuf) -> Result<(), String> {
        let mut buf: Vec<Token> = Vec::new();
        let mut conds: Vec<Cond> = Vec::new();
        let mut i = 0usize;

        while i < toks.len() {
            let t = &toks[i];
            if t.kind == TokKind::Eof {
                break;
            }
            let is_directive = t.kind == TokKind::Punct && t.text == "#" && t.at_bol;
            if !is_directive {
                let active = conds.iter().all(|c| c.cur);
                if active {
                    let mut tk = t.clone();
                    if self.line_offset != 0 {
                        tk.line = ((tk.line as i64) + self.line_offset).max(1) as usize;
                    }
                    buf.push(tk);
                }
                i += 1;
                continue;
            }

            // On a directive, first expand and output the ordinary tokens collected so far
            self.flush(&mut buf);

            i += 1;
            let name = if i < toks.len() && toks[i].is_ident() {
                let s = toks[i].text.clone();
                i += 1;
                s
            } else {
                String::new()
            };

            let parent_active = conds.iter().all(|c| c.cur);
            match name.as_str() {
                "include" => {
                    if parent_active {
                        let (target, ni) = self.parse_include(&toks, i, &dir)?;
                        i = ni;
                        let key = target.display().to_string();
                        if !self.included.contains(&key) {
                            self.included.push(key.clone());
                        }
                        let guard = self.file_guard(&target);
                        let guarded = guard.is_some();
                        let ponce = self.detect_pragma_once(&target);
                        // Guard macro already defined: short-circuit skip the recursive include
                        let skip = match &guard {
                            Some(g) => self.macros.contains_key(g),
                            None => ponce && self.once_files.contains(&key),
                        };
                        if !skip && self.active.contains(&key) && !guarded {
                            return Err(format!("recursive include of '{}'", key));
                        }
                        if !skip {
                            if ponce && !self.once_files.contains(&key) {
                                self.once_files.push(key.clone());
                            }
                            let inner = self.load(&target)?;
                            let inner_dir = target
                                .parent()
                                .map(|p| p.to_path_buf())
                                .unwrap_or_else(|| PathBuf::from("."));
                            let saved_file = self.cur_file.clone();
                            let saved_offset = self.line_offset;
                            let saved_line_file = self.line_file.clone();
                            self.cur_file = key.clone();
                            self.line_offset = 0;
                            self.line_file = None;
                            self.active.push(key);
                            self.run(inner, inner_dir)?;
                            self.cur_file = saved_file;
                            self.line_offset = saved_offset;
                            self.line_file = saved_line_file;
                            self.active.pop();
                        }
                    } else {
                        i = skip_line(&toks, i);
                    }
                }
                "define" => {
                    if parent_active {
                        i = self.parse_define(&toks, i)?;
                    } else {
                        i = skip_line(&toks, i);
                    }
                }
                "undef" => {
                    if parent_active {
                        if i < toks.len() && toks[i].is_ident() {
                            let n = toks[i].text.clone();
                            self.macros.remove(&n);
                        }
                    }
                    i = skip_line(&toks, i);
                }
                "if" => {
                    let (line, ni) = collect_line(&toks, i);
                    i = ni;
                    let v = if parent_active {
                        self.eval_if(&line, &dir)?
                    } else {
                        0
                    };
                    conds.push(Cond {
                        parent: parent_active,
                        cur: parent_active && v != 0,
                        taken: parent_active && v != 0,
                    });
                }
                "ifdef" | "ifndef" => {
                    let (line, ni) = collect_line(&toks, i);
                    i = ni;
                    let defined = line
                        .first()
                        .map(|tk| self.macros.contains_key(&tk.text))
                        .unwrap_or(false);
                    let v = if name == "ifdef" { defined } else { !defined };
                    conds.push(Cond {
                        parent: parent_active,
                        cur: parent_active && v,
                        taken: parent_active && v,
                    });
                }
                "elif" => {
                    let (line, ni) = collect_line(&toks, i);
                    i = ni;
                    match conds.last_mut() {
                        Some(c) => {
                            let want = if c.parent && !c.taken {
                                self.eval_if(&line, &dir)? != 0
                            } else {
                                false
                            };
                            c.cur = c.parent && !c.taken && want;
                            if want {
                                c.taken = true;
                            }
                        }
                        None => return Err("#elif without #if".to_string()),
                    }
                }
                "elifdef" | "elifndef" => {
                    let (line, ni) = collect_line(&toks, i);
                    i = ni;
                    let defined = line
                        .first()
                        .map(|tk| self.macros.contains_key(&tk.text))
                        .unwrap_or(false);
                    let v = if name == "elifdef" { defined } else { !defined };
                    match conds.last_mut() {
                        Some(c) => {
                            let want = c.parent && !c.taken && v;
                            c.cur = c.parent && !c.taken && want;
                            if want {
                                c.taken = true;
                            }
                        }
                        None => return Err("#elifdef without #if".to_string()),
                    }
                }
                "else" => {
                    i = skip_line(&toks, i);
                    match conds.last_mut() {
                        Some(c) => {
                            c.cur = c.parent && !c.taken;
                            c.taken = true;
                        }
                        None => return Err("#else without #if".to_string()),
                    }
                }
                "endif" => {
                    i = skip_line(&toks, i);
                    if conds.pop().is_none() {
                        return Err("#endif without #if".to_string());
                    }
                }
                "error" => {
                    if parent_active {
                        let (line, _) = collect_line(&toks, i);
                        let msg: String = line
                            .iter()
                            .map(|t| {
                                if !t.text.is_empty() {
                                    t.text.clone()
                                } else {
                                    String::from_utf8_lossy(&t.bytes).into_owned()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        return Err(format!("#error {}", msg));
                    }
                    i = skip_line(&toks, i);
                }
                "warning" => {
                    if parent_active {
                        let (line, _) = collect_line(&toks, i);
                        let msg: String = line
                            .iter()
                            .map(|t| {
                                if !t.text.is_empty() {
                                    t.text.clone()
                                } else {
                                    String::from_utf8_lossy(&t.bytes).into_owned()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        self.warnings.push(format!("#warning {}", msg));
                    }
                    i = skip_line(&toks, i);
                }
                "line" => {
                    if parent_active {
                        i = self.parse_line(&toks, i)?;
                    } else {
                        i = skip_line(&toks, i);
                    }
                }
                "pragma" => {
                    if parent_active {
                        let (line, ni) = collect_line(&toks, i);
                        let first = line.first().map(|t| t.text.as_str());
                        match first {
                            Some("pack") => {
                                // `#pragma pack` changes struct layout, which the
                                // parser decides, so leave a marker in the token
                                // stream instead of dropping the directive.
                                self.out.extend(pack_marker(&line, t.line));
                            }Some("message") => {
                                let msg: String = line
                                    .iter()
                                    .skip(1)
                                    .map(|t| {
                                        if !t.text.is_empty() {
                                            t.text.clone()
                                        } else {
                                            String::from_utf8_lossy(&t.bytes).into_owned()
                                        }
                                    })
                                    .collect::<Vec<_>>()
                                    .join(" ");
                                self.warnings.push(format!("#pragma message {}", msg));
                            }
                            _ => {}
                        }
                        i = ni;
                    } else {
                        i = skip_line(&toks, i);
                    }
                }
                "" => {
                    i = skip_line(&toks, i);
                }
                other => {
                    // Unknown directives inside an inactive conditional branch are only skipped, not diagnosed
                    if parent_active {
                        return Err(format!("unknown preprocessor directive '#{}'", other));
                    }
                    i = skip_line(&toks, i);
                }
            }
        }

        self.flush(&mut buf);
        if !conds.is_empty() {
            return Err("#if without #endif".to_string());
        }
        Ok(())
    }

    fn flush(&mut self, buf: &mut Vec<Token>) {
        if buf.is_empty() {
            return;
        }
        let input = std::mem::take(buf);
        let expanded = self.expand(&input, 0);
        self.out.extend(expanded);
    }

    fn parse_include(
        &self,
        toks: &[Token],
        i: usize,
        dir: &Path,
    ) -> Result<(PathBuf, usize), String> {
        if i >= toks.len() {
            return Err("#include with no file name".to_string());
        }
        if toks[i].kind == TokKind::Str {
            let name = String::from_utf8_lossy(&toks[i].bytes).to_string();
            let p = self
                .resolve_include(&name, true, dir)
                .ok_or_else(|| format!("cannot find include file \"{}\"", name))?;
            return Ok((p, i + 1));
        }
        if toks[i].is("<") {
            let mut j = i + 1;
            let mut name = String::new();
            while j < toks.len() && !toks[j].is(">") {
                name.push_str(&toks[j].text);
                j += 1;
            }
            if j >= toks.len() {
                return Err("unterminated #include <...>".to_string());
            }
            let p = self
                .resolve_include(&name, false, dir)
                .ok_or_else(|| format!("cannot find include file <{}>", name))?;
            return Ok((p, j + 1));
        }
        Err("invalid #include directive".to_string())
    }

    fn parse_define(&mut self, toks: &[Token], i: usize) -> Result<usize, String> {
        if i >= toks.len() || !toks[i].is_ident() {
            return Err("#define requires a macro name".to_string());
        }
        let name = toks[i].text.clone();
        let mut j = i + 1;
        let mut params: Option<Vec<String>> = None;
        let mut variadic = false;

        // Function-like macro: a '(' immediately follows the name (no whitespace in between)
        if j < toks.len() && toks[j].is("(") && !toks[j].space {
            j += 1;
            let mut ps: Vec<String> = Vec::new();
            loop {
                if j < toks.len() && toks[j].is(")") {
                    j += 1;
                    break;
                }
                if j < toks.len() && toks[j].is("...") {
                    variadic = true;
                    j += 1;
                    if j < toks.len() && toks[j].is(")") {
                        j += 1;
                        break;
                    }
                    return Err("#define: malformed variadic parameter".to_string());
                }
                if j >= toks.len() {
                    return Err("#define: unterminated parameter list".to_string());
                }
                if toks[j].is_ident() {
                    ps.push(toks[j].text.clone());
                    j += 1;
                } else {
                    return Err("#define: expected parameter name".to_string());
                }
                if j < toks.len() && toks[j].is(",") {
                    j += 1;
                    continue;
                }
            }
            params = Some(ps);
        }

        let (body, ni) = collect_line(toks, j);
        self.macros.insert(
            name,
            Macro {
                params,
                body,
                variadic,
            },
        );
        Ok(ni)
    }

    /// `#line N ["file"]`: make the next line logical N and, when a file name
    /// is given, switch the logical file reported by `__FILE__`.
    fn parse_line(&mut self, toks: &[Token], i: usize) -> Result<usize, String> {
        if i >= toks.len() || toks[i].kind != TokKind::Num {
            return Err("#line requires a line number".to_string());
        }
        let n = toks[i].val;
        let mut j = i + 1;
        let mut fname: Option<String> = None;
        if j < toks.len() && toks[j].kind == TokKind::Str {
            fname = Some(String::from_utf8_lossy(&toks[j].bytes).to_string());
            j += 1;
        }
        // toks[i] sits on the same physical line as the directive; the first
        // line after the directive is toks[i].line + 1 and must read as n.
        self.line_offset = n - ((toks[i].line as i64) + 1);
        self.line_file = fname;
        while j < toks.len() && !toks[j].at_bol && toks[j].kind != TokKind::Eof {
            j += 1;
        }
        Ok(j)
    }

    fn expand(&mut self, input: &[Token], depth: usize) -> Vec<Token> {
        let mut out: Vec<Token> = Vec::new();
        let mut i = 0usize;
        if depth > 200 {
            return input.to_vec();
        }
        while i < input.len() {
            let t = &input[i];
            if t.is_ident() {
                // Dynamic predefined macros: evaluated per expansion site.
                match t.text.as_str() {
                    "__FILE__" | "__BASE_FILE__" => {
                        let name = if t.text == "__FILE__" {
                            self.line_file.clone().unwrap_or_else(|| self.cur_file.clone())
                        } else {
                            self.base_file.clone()
                        };
                        let mut nk = Token::eof(t.line);
                        nk.kind = TokKind::Str;
                        nk.bytes = name.clone().into_bytes();
                        out.push(nk);
                        i += 1;
                        continue;
                    }
                    "__LINE__" => {
                        let mut nk = Token::eof(t.line);
                        nk.kind = TokKind::Num;
                        nk.text = t.line.to_string();
                        nk.val = t.line as i64;
                        out.push(nk);
                        i += 1;
                        continue;
                    }
                    "__DATE__" => {
                        let mut nk = Token::eof(t.line);
                        nk.kind = TokKind::Str;
                        nk.bytes = self.date_str.clone().into_bytes();
                        out.push(nk);
                        i += 1;
                        continue;
                    }
                    "__TIME__" => {
                        let mut nk = Token::eof(t.line);
                        nk.kind = TokKind::Str;
                        nk.bytes = self.time_str.clone().into_bytes();
                        out.push(nk);
                        i += 1;
                        continue;
                    }
                    "__COUNTER__" => {
                        let mut nk = Token::eof(t.line);
                        nk.kind = TokKind::Num;
                        nk.text = self.counter.to_string();
                        nk.val = self.counter as i64;
                        self.counter += 1;
                        out.push(nk);
                        i += 1;
                        continue;
                    }
                    _ => {}
                }
                if let Some(m) = self.macros.get(&t.text).cloned() {
                    match &m.params {
                        Some(params) => {
                            if i + 1 < input.len() && input[i + 1].is("(") {
                                let (args, next) = collect_args(input, i + 1);
                                let mut sub: Vec<Vec<Token>> = Vec::new();
                                for a in args.iter() {
                                    sub.push(self.expand(a, depth + 1));
                                }
                                let body = substitute(params, &m.body, &sub, m.variadic);
                                let e = self.expand(&body, depth + 1);
                                out.extend(e);
                                i = next;
                                continue;
                            }
                        }
                        None => {
                            if !self.macro_active.contains(&t.text) {
                                self.macro_active.push(t.text.clone());
                                let body = self.expand(&m.body, depth + 1);
                                let body = paste_tokens(&body);
                                self.macro_active.pop();
                                // An alias points to a function-like macro: the leading identifier of the body is a function-like macro and the original input
                                // immediately follows with '(', so expand it directly as a function-like macro (standard C rescan rule).
                                if let Some(lead) = body.first() {
                                    if lead.is_ident() {
                                        if let Some(fm) =
                                            self.macros.get(&lead.text).cloned()
                                        {
                                            if fm.params.is_some()
                                                && i + 1 < input.len()
                                                && input[i + 1].is("(")
                                            {
                                                let (args, next) =
                                                    collect_args(input, i + 1);
                                                let mut sub: Vec<Vec<Token>> =
                                                    Vec::new();
                                                for a in args.iter() {
                                                    sub.push(self.expand(
                                                        a,
                                                        depth + 1,
                                                    ));
                                                }
                                                let fb = substitute(
                                                    fm.params.as_ref().unwrap(),
                                                    &fm.body,
                                                    &sub,
                                                    fm.variadic,
                                                );
                                                let e =
                                                    self.expand(&fb, depth + 1);
                                                out.extend(e);
                                                i = next;
                                                continue;
                                            }
                                        }
                                    }
                                }
                                out.extend(body);
                                i += 1;
                                continue;
                            }
                        }
                    }
                }
            }
            out.push(t.clone());
            i += 1;
        }
        out
    }

    fn eval_if(&mut self, line: &[Token], dir: &Path) -> Result<i64, String> {
        // Handle defined(X) / defined X
        let mut toks: Vec<Token> = Vec::new();
        let mut i = 0usize;
        while i < line.len() {
            let t = &line[i];
            if t.is_ident() && t.text == "defined" {
                let mut j = i + 1;
                let mut paren = false;
                if j < line.len() && line[j].is("(") {
                    paren = true;
                    j += 1;
                }
                if j >= line.len() || !line[j].is_ident() {
                    return Err("defined() requires an identifier".to_string());
                }
                let name = line[j].text.clone();
                j += 1;
                if paren {
                    if j >= line.len() || !line[j].is(")") {
                        return Err("defined( missing ')'".to_string());
                    }
                    j += 1;
                }
                let mut nk = Token::eof(t.line);
                nk.kind = TokKind::Num;
                nk.val = if self.macros.contains_key(&name) { 1 } else { 0 };
                toks.push(nk);
                i = j;
                continue;
            }
            if t.is_ident()
                && matches!(
                    t.text.as_str(),
                    "__has_include" | "__has_attribute" | "__has_builtin" | "__has_c_attribute"
                )
                && i + 1 < line.len()
                && line[i + 1].is("(")
            {
                let (args, next) = collect_args(line, i + 1);
                let operand = args.first();
                let v: i64 = match t.text.as_str() {
                    "__has_include" => self.eval_has_include(operand, dir),
                    "__has_attribute" => has_attribute(first_ident(operand)),
                    "__has_builtin" => has_builtin(first_ident(operand)),
                    "__has_c_attribute" => 0, // [[...]] attributes are not implemented yet
                    _ => 0,
                };
                let mut nk = Token::eof(t.line);
                nk.kind = TokKind::Num;
                nk.val = v;
                toks.push(nk);
                i = next;
                continue;
            }
            toks.push(t.clone());
            i += 1;
        }
        let expanded = self.expand(&toks, 0);
        if expanded.is_empty() {
            return Err("#if with no expression".to_string());
        }
        let mut p = CondParser { toks: &expanded, pos: 0 };
        let here = expanded.first().map(|t| t.line).unwrap_or(0);
        let v = match p.cond() {
            Ok(v) => v,
            // Carry the location of the directive so the diagnostic can point
            // at the line that holds the failing #if.
            Err(m) => {
                if here > 0 && !self.cur_file.is_empty() {
                    return Err(format!("{}:{}: {}", self.cur_file, here, m));
                }
                return Err(m);
            }
        };
        if p.pos != expanded.len() {
            let msg = format!(
                "#if: trailing tokens after expression: '{}'",
                expanded[p.pos].text
            );
            if here > 0 && !self.cur_file.is_empty() {
                return Err(format!("{}:{}: {}", self.cur_file, here, msg));
            }
            return Err(msg);
        }
        Ok(v)
    }

    /// `__has_include(<...>)` / `__has_include("...")`: 1 when the header can
    /// be resolved, else 0. The operand is macro-expanded first.
    fn eval_has_include(&mut self, operand: Option<&Vec<Token>>, dir: &Path) -> i64 {
        let toks = match operand {
            Some(t) => self.expand(t, 0),
            None => return 0,
        };
        if toks.is_empty() {
            return 0;
        }
        if toks[0].kind == TokKind::Str {
            let name = String::from_utf8_lossy(&toks[0].bytes).to_string();
            return self.resolve_include(&name, true, dir).is_some() as i64;
        }
        if toks[0].is("<") {
            let mut name = String::new();
            for t in toks.iter().skip(1) {
                if t.is(">") {
                    break;
                }
                name.push_str(&t.text);
            }
            return self.resolve_include(&name, false, dir).is_some() as i64;
        }
        if toks[0].is_ident() {
            return self.resolve_include(&toks[0].text, false, dir).is_some() as i64;
        }
        0
    }
}

/// Current wall-clock date/time for `__DATE__` / `__TIME__`, in the format
/// mandated by ISO C: "Mmm dd yyyy" and "hh:mm:ss" (UTC is not required, but
/// the local time of the build host is what gcc reports).
fn current_date_time() -> (String, String) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86400) as i64;
    let tod = secs % 86400;
    let (y, m, d) = civil_from_days(days);
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let date = format!("{} {:2} {}", MONTHS[(m as usize) - 1], d, y);
    let time = format!("{:02}:{:02}:{:02}", tod / 3600, (tod % 3600) / 60, tod % 60);
    (date, time)
}

/// Howard Hinnant's civil_from_days: days since 1970-01-01 -> (year, month, day).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// First identifier of a `__has_*` operand token list, or "".
fn first_ident(operand: Option<&Vec<Token>>) -> &str {
    operand
        .and_then(|t| t.first())
        .filter(|t| t.is_ident())
        .map(|t| t.text.as_str())
        .unwrap_or("")
}

/// `__has_builtin(x)` returns 1 only for builtins rcc actually implements.
fn has_builtin(name: &str) -> i64 {
    matches!(
        name,
        "__builtin_expect"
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
    ) as i64
}

/// `__has_attribute(x)` returns 1 only for attributes that actually change
/// layout; attributes rcc parses but ignores are intentionally reported as 0.
fn has_attribute(name: &str) -> i64 {
    matches!(name, "aligned" | "packed" | "__aligned__" | "__packed__") as i64
}

fn detect_guard(toks: &[Token]) -> Option<String> {
    let n = toks.len();
    let mut i = 0;
    while i < n
        && !(toks[i].kind == TokKind::Punct && toks[i].text == "#" && toks[i].at_bol)
    {
        i += 1;
    }
    if i + 1 >= n {
        return None;
    }
    let name = match toks[i + 1].text.as_str() {
        "ifndef" => toks
            .get(i + 2)
            .filter(|t| t.is_ident())
            .map(|t| t.text.clone())?,
        "if" => {
            let mut j = i + 2;
            if toks.get(j).map(|t| t.text.as_str()) == Some("!") {
                j += 1;
            }
            if toks.get(j).map(|t| t.text.as_str()) != Some("defined") {
                return None;
            }
            j += 1;
            if toks.get(j).map(|t| t.text.as_str()) == Some("(") {
                j += 1;
            }
            toks.get(j).filter(|t| t.is_ident()).map(|t| t.text.clone())?
        }
        _ => return None,
    };
    // A leading `#ifndef X` is only an include guard when the very next directive
    // defines X. Headers that probe a feature first, e.g.
    //   #ifndef __GLIBC_INTERNAL_STARTING_HEADER_IMPLEMENTATION
    //   # error "Never include this header directly"
    //   #endif
    // would otherwise be skipped whole as soon as a caller defines X, and the
    // declarations in that header would vanish without a word.
    let mut j = i + 2;
    while j < n
        && !(toks[j].kind == TokKind::Punct && toks[j].text == "#" && toks[j].at_bol)
    {
        j += 1;
    }
    if j + 2 >= n {
        return None;
    }
    if toks[j + 1].text != "define" || toks[j + 2].text != name {
        return None;
    }
    // The guard has to wrap the whole file. A header may open with an
    // `#ifndef X` / `#define X` block that only protects a section and then go
    // on with unguarded text, e.g. <stdarg.h> serving `__need___va_list`; such
    // a file must stay readable on a second include.
    let mut depth = 1usize;
    let mut k = j;
    while k < n {
        if toks[k].kind == TokKind::Punct && toks[k].text == "#" && toks[k].at_bol {
            if let Some(d) = toks.get(k + 1) {
                match d.text.as_str() {
                    "if" | "ifdef" | "ifndef" => depth += 1,
                    "endif" => {
                        depth -= 1;
                        if depth == 0 {
                            // Everything after the closing #endif must be the
                            // end-of-file marker, nothing else.
                            let mut t = k + 2;
                            while t < n && toks[t].kind == TokKind::Eof {
                                t += 1;
                            }
                            return if t >= n { Some(name) } else { None };
                        }
                    }
                    _ => {}
                }
            }
        }
        k += 1;
    }
    None
}

/// Marker emitted for `#pragma pack(...)`: `__rcc_pragma_pack ( <args...> )`.
/// The parser consumes it in declaration and statement position and keeps the
/// resulting alignment state, so a struct defined while the pragma is active
/// is laid out with that packing instead of the natural alignment.
fn pack_marker(line: &[Token], at: usize) -> Vec<Token> {
    let mut head = Token::eof(at);
    head.kind = TokKind::Ident;
    head.text = "__rcc_pragma_pack".to_string();
    head.at_bol = true;
    let mut out = vec![head];
    // `line` starts with the pragma name itself; what follows is `( ... )`.
    for t in line.iter().skip(1) {
        let mut c = t.clone();
        if c.text.is_empty() && c.kind == TokKind::Num {
            c.text = c.val.to_string();
        }
        c.at_bol = false;
        out.push(c);
    }
    out
}

fn skip_line(toks: &[Token], i: usize) -> usize {    let mut j = i;
    while j < toks.len() && !toks[j].at_bol && toks[j].kind != TokKind::Eof {
        j += 1;
    }
    j
}

fn collect_line(toks: &[Token], i: usize) -> (Vec<Token>, usize) {
    let mut j = i;
    let mut out = Vec::new();
    while j < toks.len() && !toks[j].at_bol && toks[j].kind != TokKind::Eof {
        out.push(toks[j].clone());
        j += 1;
    }
    (out, j)
}

fn collect_args(input: &[Token], lparen: usize) -> (Vec<Vec<Token>>, usize) {
    let mut args: Vec<Vec<Token>> = Vec::new();
    let mut cur: Vec<Token> = Vec::new();
    let mut depth = 0usize;
    let mut i = lparen; // points at '('
    let mut any = false;
    i += 1;
    while i < input.len() {
        let t = &input[i];
        if t.is("(") {
            depth += 1;
            cur.push(t.clone());
            any = true;
        } else if t.is(")") {
            if depth == 0 {
                if any || !cur.is_empty() {
                    args.push(cur);
                }
                return (args, i + 1);
            }
            depth -= 1;
            cur.push(t.clone());
        } else if t.is(",") && depth == 0 {
            args.push(std::mem::take(&mut cur));
            any = true;
        } else {
            cur.push(t.clone());
            any = true;
        }
        i += 1;
    }
    (args, i)
}

// Concatenate the text of two tokens and re-determine what it is
fn paste_token(l: &Token, r: &Token) -> Token {
    let mut t = Token::eof(l.line);
    if l.kind == TokKind::Str && r.kind == TokKind::Str {
        let mut b = l.bytes.clone();
        b.extend(r.bytes.iter().cloned());
        t.kind = TokKind::Str;
        t.bytes = b;
        return t;
    }
    let lt = if l.kind == TokKind::Num && l.text.is_empty() {
        l.val.to_string()
    } else {
        l.text.clone()
    };
    let rt = if r.kind == TokKind::Num && r.text.is_empty() {
        r.val.to_string()
    } else {
        r.text.clone()
    };
    let text = format!("{}{}", lt, rt);
    t.text = text.clone();
    let first = text.as_bytes().first().copied().unwrap_or(b' ');
    if first.is_ascii_digit() {
        t.kind = TokKind::Num;
        let core = text.trim_end_matches(|c: char| matches!(c, 'u' | 'U' | 'l' | 'L'));
        let parsed: Option<u64> = if let Some(h) = core.strip_prefix("0x").or_else(|| core.strip_prefix("0X")) {
            u64::from_str_radix(h, 16).ok()
        } else if core.len() > 1 && core.starts_with('0') {
            u64::from_str_radix(&core[1..], 8).ok()
        } else {
            core.parse::<u64>().ok()
        };
        t.val = parsed.unwrap_or(0) as i64;
    } else if first == b'"' || first == b'\'' {
        // Cases that paste into a string/char literal are rare; fall back to an identifier
        t.kind = TokKind::Ident;
    } else {
        t.kind = TokKind::Ident;
    }
    t
}

fn paste_tokens(body: &[Token]) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < body.len() {
        let t = &body[i];
        if t.is("##") {
            let left = out.pop();
            let right = body.get(i + 1).cloned();
            match (left, right) {
                (Some(l), Some(r)) => {
                    out.push(paste_token(&l, &r));
                    i += 2;
                }
                (Some(l), None) => {
                    out.push(l);
                    i += 1;
                }
                (None, Some(r)) => {
                    out.push(r);
                    i += 2;
                }
                (None, None) => {
                    i += 1;
                }
            }
            continue;
        }
        out.push(t.clone());
        i += 1;
    }
    out
}

fn substitute(params: &[String], body: &[Token], args: &[Vec<Token>], variadic: bool) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0usize;
    while i < body.len() {
        let t = &body[i];
        if t.is("##") {
            // token paste: merge the last token on the left with the token on the right into one
            let mut right: Vec<Token> = Vec::new();
            let mut j = i + 1;
            if j < body.len() {
                let rt = &body[j];
                if rt.is_ident() {
                    if let Some(idx) = params.iter().position(|p| *p == rt.text) {
                        if let Some(a) = args.get(idx) {
                            right.extend(a.iter().cloned());
                        }
                        j += 1;
                    } else {
                        right.push(rt.clone());
                        j += 1;
                    }
                } else {
                    right.push(rt.clone());
                    j += 1;
                }
            }
            if !right.is_empty() {
                if let Some(left) = out.pop() {
                    let merged = paste_token(&left, &right[0]);
                    out.push(merged);
                    out.extend(right[1..].iter().cloned());
                } else {
                    out.extend(right.iter().cloned());
                }
            }
            i = j;
            continue;
        }
        if t.is("#") && i + 1 < body.len() {
            if let Some(idx) = params.iter().position(|p| *p == body[i + 1].text) {
                let s = args
                    .get(idx)
                    .map(|a| {
                        a.iter()
                            .map(|tk| {
                                if tk.kind == TokKind::Str {
                                    String::from_utf8_lossy(&tk.bytes).to_string()
                                } else if tk.kind == TokKind::Num {
                                    tk.val.to_string()
                                } else {
                                    tk.text.clone()
                                }
                            })
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                let mut nk = Token::eof(t.line);
                nk.kind = TokKind::Str;
                nk.bytes = s.into_bytes();
                out.push(nk);
                i += 2;
                continue;
            }
        }
        if t.is_ident() {
            if t.text == "__VA_OPT__" && variadic && i + 1 < body.len() && body[i + 1].is("(") {
                let mut depth = 0usize;
                let mut j = i + 1; // points at '('
                let mut inner: Vec<Token> = Vec::new();
                j += 1;
                while j < body.len() {
                    if body[j].is("(") {
                        depth += 1;
                        inner.push(body[j].clone());
                    } else if body[j].is(")") {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                        inner.push(body[j].clone());
                    } else {
                        inner.push(body[j].clone());
                    }
                    j += 1;
                }
                let next = if j < body.len() { j + 1 } else { j };
                let varargs_empty = args.len() <= params.len()
                    || (args.len() == params.len() + 1
                        && args.get(params.len()).map(|a| a.is_empty()).unwrap_or(false));
                if !varargs_empty {
                    let sub = substitute(params, &inner, args, variadic);
                    out.extend(sub);
                }
                i = next;
                continue;
            }
            if let Some(idx) = params.iter().position(|p| *p == t.text) {
                let empty: Vec<Token> = Vec::new();
                let a = args.get(idx).unwrap_or(&empty);
                out.extend(a.iter().cloned());
                i += 1;
                continue;
            }
            if t.text == "__VA_ARGS__" && variadic {
                for (k, a) in args.iter().enumerate() {
                    if k >= params.len() {
                        if k > params.len() {
                            let mut comma = Token::eof(t.line);
                            comma.kind = TokKind::Punct;
                            comma.text = ",".to_string();
                            out.push(comma);
                        }
                        out.extend(a.iter().cloned());
                    }
                }
                i += 1;
                continue;
            }
        }
        out.push(t.clone());
        i += 1;
    }
    paste_tokens(&out)
}
struct CondParser<'a> {
    toks: &'a [Token],
    pos: usize,
}

impl<'a> CondParser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.toks.get(self.pos)
    }
    fn eat(&mut self, s: &str) -> bool {
        if let Some(t) = self.peek() {
            if t.text == s {
                self.pos += 1;
                return true;
            }
        }
        false
    }
    fn cond(&mut self) -> Result<i64, String> {
        let c = self.logor()?;
        if self.eat("?") {
            let a = self.cond()?;
            if !self.eat(":") {
                return Err("#if: expected ':'".to_string());
            }
            let b = self.cond()?;
            return Ok(if c != 0 { a } else { b });
        }
        Ok(c)
    }
    fn logor(&mut self) -> Result<i64, String> {
        let mut v = self.logand()?;
        while self.eat("||") {
            let r = self.logand()?;
            v = ((v != 0) || (r != 0)) as i64;
        }
        Ok(v)
    }
    fn logand(&mut self) -> Result<i64, String> {
        let mut v = self.bitor()?;
        while self.eat("&&") {
            let r = self.bitor()?;
            v = ((v != 0) && (r != 0)) as i64;
        }
        Ok(v)
    }
    fn bitor(&mut self) -> Result<i64, String> {
        let mut v = self.bitxor()?;
        while self.eat("|") {
            v |= self.bitxor()?;
        }
        Ok(v)
    }
    fn bitxor(&mut self) -> Result<i64, String> {
        let mut v = self.bitand()?;
        while self.eat("^") {
            v ^= self.bitand()?;
        }
        Ok(v)
    }
    fn bitand(&mut self) -> Result<i64, String> {
        let mut v = self.equality()?;
        while self.eat("&") {
            v &= self.equality()?;
        }
        Ok(v)
    }
    fn equality(&mut self) -> Result<i64, String> {
        let mut v = self.relational()?;
        loop {
            if self.eat("==") {
                v = (v == self.relational()?) as i64;
            } else if self.eat("!=") {
                v = (v != self.relational()?) as i64;
            } else {
                return Ok(v);
            }
        }
    }
    fn relational(&mut self) -> Result<i64, String> {
        let mut v = self.shift()?;
        loop {
            if self.eat("<") {
                v = (v < self.shift()?) as i64;
            } else if self.eat("<=") {
                v = (v <= self.shift()?) as i64;
            } else if self.eat(">") {
                v = (v > self.shift()?) as i64;
            } else if self.eat(">=") {
                v = (v >= self.shift()?) as i64;
            } else {
                return Ok(v);
            }
        }
    }
    fn shift(&mut self) -> Result<i64, String> {
        let mut v = self.add()?;
        loop {
            if self.eat("<<") {
                v = v.wrapping_shl(self.add()? as u32);
            } else if self.eat(">>") {
                v = v.wrapping_shr(self.add()? as u32);
            } else {
                return Ok(v);
            }
        }
    }
    fn add(&mut self) -> Result<i64, String> {
        let mut v = self.mul()?;
        loop {
            if self.eat("+") {
                v = v.wrapping_add(self.mul()?);
            } else if self.eat("-") {
                v = v.wrapping_sub(self.mul()?);
            } else {
                return Ok(v);
            }
        }
    }
    fn mul(&mut self) -> Result<i64, String> {
        let mut v = self.unary()?;
        loop {
            if self.eat("*") {
                v = v.wrapping_mul(self.unary()?);
            } else if self.eat("/") {
                let r = self.unary()?;
                if r == 0 {
                    return Err("division by zero in #if".to_string());
                }
                v /= r;
            } else if self.eat("%") {
                let r = self.unary()?;
                if r == 0 {
                    return Err("division by zero in #if".to_string());
                }
                v %= r;
            } else {
                return Ok(v);
            }
        }
    }
    fn unary(&mut self) -> Result<i64, String> {
        if self.eat("!") {
            return Ok((self.unary()? == 0) as i64);
        }
        if self.eat("-") {
            return Ok(self.unary()?.wrapping_neg());
        }
        if self.eat("+") {
            return self.unary();
        }
        if self.eat("~") {
            return Ok(!self.unary()?);
        }
        self.primary()
    }
    fn primary(&mut self) -> Result<i64, String> {
        if self.eat("(") {
            let v = self.cond()?;
            if !self.eat(")") {
                return Err("#if: expected ')'".to_string());
            }
            return Ok(v);
        }
        match self.peek() {
            Some(t) if t.kind == TokKind::Num => {
                let v = t.val;
                self.pos += 1;
                Ok(v)
            }
            Some(t) if t.kind == TokKind::Ident => {
                // An undefined identifier in #if evaluates to 0. If it is
                // immediately followed by '(' it is an unexpanded function-like
                // macro call (token paste / variadic comma cherry-pick are not
                // modeled); report an explicit block instead of leaving the
                // parenthesis as a trailing-token error.
                let n = self.pos + 1;
                if n < self.toks.len() && self.toks[n].is("(") {
                    return Err(format!(
                        "#if: '{}' is not defined, so the call '{}(...)' cannot be evaluated",
                        t.text, t.text
                    ));
                }
                // Undefined identifiers in #if evaluate to 0.
                self.pos += 1;
                Ok(0)
            }
            Some(t) => Err(format!("#if: unexpected token '{}'", t.text)),
            None => Err("#if: unexpected end of expression".to_string()),
        }
    }
}
