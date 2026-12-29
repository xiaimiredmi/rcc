// Diagnostics: stable codes, source locations, explanations and automatic
// fixes. The compiler proper reports plain messages; this module turns them
// into rustc/rust-analyzer style output without touching every call site.

pub struct Diag {
    pub code: &'static str,
    pub line: usize,
    pub col: usize,
    pub span: usize,
    pub msg: String,
    pub help: &'static str,
    pub suggestion: Option<String>,
    pub note: Option<String>,
}

/// Split "line 12: something bad" into its parts.
pub fn split(raw: &str) -> (usize, String) {
    if let Some(rest) = raw.strip_prefix("line ") {
        let mut it = rest.splitn(2, ':');
        let num = it.next().unwrap_or("").trim();
        let tail = it.next().unwrap_or("").trim();
        if let Ok(n) = num.parse::<usize>() {
            return (n, tail.to_string());
        }
        return (0, raw.to_string());
    }
    // The lexer reports "path:LINE: message"; the parser reports "message at
    // line LINE". Accept the first shape so both carry a real location.
    let b = raw.as_bytes();
    let mut found: Option<(usize, usize)> = None;
    for i in 0..b.len() {
        if b[i] != b':' {
            continue;
        }
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > i + 1 && j < b.len() && b[j] == b':' {
            found = Some((i, j));
        }
    }
    if let Some((colon, after)) = found {
        if let Ok(n) = raw[colon + 1..after].parse::<usize>() {
            return (n, raw[after + 1..].trim().to_string());
        }
    }
    (0, raw.to_string())
}

fn code_of(msg: &str) -> (&'static str, &'static str) {
    let m = msg;
    if m.contains("incompatible pointer types") {
        return (
            "E0306",
            "a pointer is passed to a parameter whose pointee has a different width",
        );
    }
    if m.contains("undefined identifier") {
        return ("E0101", "a name is used that is not declared in this scope");
    }
    if m.contains("undefined symbol") {
        // The thread library is a separate C library component that only the
        // dynamic link provides, so say that instead of a bare symbol error.
        if m.contains("'pthread_")
            || m.contains("'thrd_")
            || m.contains("'mtx_")
            || m.contains("'cnd_")
            || m.contains("'tss_")
        {
            return (
                "E0102",
                "pthreads come from the shared C library; link without -static",
            );
        }
        return (
            "E0102",
            "the linker could not resolve a symbol; declare it or add the definition",
        );
    }
    if m.contains("redefinition") || m.contains("conflicting types") {
        return ("E0103", "the same name is declared twice in one scope");
    }
    if m.contains("implicit declaration") {
        return ("E0104", "a function is called before it is declared");
    }
    if m.contains("outside loop") || m.contains("outside switch") {
        return (
            "E0206",
            "a jump statement is used where there is no enclosing loop or switch",
        );
    }
    if m.contains("no member named") {
        return ("E0304", "the struct or union has no field with that name");
    }
    if m.contains("cannot return a value") || m.contains("void function cannot return") {
        return ("E0305", "a function declared void must not return a value");
    }
    if m.contains("expected ';'") {
        return ("E0201", "a semicolon is missing at the end of a statement");
    }
    if m.contains("expected ')'") || m.contains("expected ']'") {
        return ("E0202", "a closing bracket is missing");
    }
    if m.contains("expected '}'") {
        return ("E0203", "a closing brace is missing");
    }
    if m.contains("expected") {
        return ("E0204", "the parser expected a different token here");
    }
    if m.contains("unterminated") || m.contains("unclosed") || m.contains("newline in string") {
        return ("E0501", "a comment, string or character literal is not closed");
    }
    if m.contains("malformed")
        || m.contains("invalid suffix")
        || m.contains("invalid character")
        || m.contains("stray")
        || m.contains("invalid digit")
        || m.contains("empty character")
    {
        return (
            "E0503",
            "the token is not valid C; check for a stray character, a bad suffix or an empty literal",
        );
    }
    if m.contains("cannot find include") || m.contains("include file") {
        return ("E0502", "an included file could not be found");
    }
    if m.contains("not supported")
        || m.contains("unsupported")
        || m.contains("is not implemented")
        || m.contains("no ... support")
    {
        return ("E0400", "this construct is not implemented for the chosen target");
    }
    if m.contains("type mismatch")
        || m.contains("incompatible")
        || m.contains("cannot convert")
        || m.contains("cannot assign")
    {
        return ("E0301", "the types on both sides are not compatible");
    }
    if m.contains("constant expression") || m.contains("not a constant") {
        return ("E0302", "an initializer used a value that is not known at compile time");
    }
    if m.contains("negative array size") || m.contains("array size") {
        return ("E0303", "the array size is not a usable value");
    }
    ("E0000", "the compiler reported an error")
}

pub fn explain(code: &str) -> Option<&'static str> {
    let text = match code {
        "E0101" => {
            "A name was used without any visible declaration. Check:\n\
             - the spelling/capitalization matches the declared name;\n\
             - a local variable was declared before its use;\n\
             - a function prototype or definition exists, and the call matches it;\n\
             - the standard header that declares it was included (e.g. <stdio.h>\n\
               for printf/scanf). If the header was included, it may have failed\n\
               to parse, so its declarations were not registered."
        }
        "E0102" => {
            "A symbol stayed unresolved until the link step.\n\
             Either the definition is missing from the files you passed, or the\n\
             declaration does not match the definition exactly."
        }
        "E0103" => {
            "Two declarations of the same name appear in one scope.\n\
             Rename one of them, or merge them into a single declaration."
        }
        "E0104" => {
            "A function was called without a previous declaration. In C89 that is\n\
             an implicit int declaration; add a prototype to make the call checked."
        }
        "E0201" => "Every expression statement and declaration ends with a semicolon.",
        "E0202" => "Brackets must be balanced: every '(' needs a ')' and every '[' a '['.",
        "E0203" => "Braces must be balanced: every '{' needs a matching '}'.",
        "E0204" => {
            "The token stream does not match the grammar at this point. The message\n\
             names the token that would have been valid."
        }
        "E0301" => {
            "The value being stored or passed does not have a compatible type.\n\
             Add an explicit cast when the conversion is intended."
        }
        "E0302" => {
            "Objects with static storage duration are initialized before main runs,\n\
             so their initializers must be constant expressions."
        }
        "E0303" => "Array sizes must be positive constants, or a runtime expression for a VLA.",
        "E0306" => {
            "The pointer and the parameter agree on being pointers, but the objects\n\
             they point at have different sizes, so the callee would read or write\n\
             past the object. This happens most often on Windows, where `long` is\n\
             32 bits while `time_t` and `size_t` are 64: declare the variable with\n\
             the exact type the prototype names (for example `time_t`), or add an\n\
             explicit cast when the mismatch is intended."
        }
        "E0400" => {
            "The construct is valid C but this backend does not implement it yet.\n\
             Choose another target with --target, or restructure the code."
        }
        "E0501" => "A string, character literal or block comment reaches end of file unclosed.",
        "E0502" => {
            "The preprocessor could not open the named file. Check the include path\n\
             (-I) and the spelling of the header."
        }
        _ => return None,
    };
    Some(text)
}

/// Levenshtein distance, capped so that long names stay cheap.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            let mut v = prev[j] + 1;
            if cur[j - 1] + 1 < v {
                v = cur[j - 1] + 1;
            }
            if prev[j - 1] + cost < v {
                v = prev[j - 1] + cost;
            }
            cur[j] = v;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || c == '_'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Every identifier that appears in the source, in order of appearance.
fn identifiers(src: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if is_ident_start(chars[i]) {
            let start = i;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            out.push(chars[start..i].iter().collect());
        } else {
            i += 1;
        }
    }
    out
}

/// rust-analyzer style "did you mean" for an unknown name.
pub fn suggest_name(name: &str, src: &str) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for cand in identifiers(src) {
        if cand == name {
            continue;
        }
        let d = distance(name, &cand);
        let limit = if name.len() <= 4 { 1 } else { 2 };
        if d == 0 || d > limit {
            continue;
        }
        match &best {
            Some((bd, _)) if *bd <= d => {}
            _ => best = Some((d, cand)),
        }
    }
    best.map(|(_, s)| s)
}

pub fn build(raw: &str, src: &str) -> Diag {
    let (line, msg) = split(raw);
    let (code, help) = code_of(&msg);
    let mut suggestion = None;
    let mut token: Option<String> = None;
    if let Some(start) = msg.find('\'') {
        if let Some(endrel) = msg[start + 1..].find('\'') {
            let name = msg[start + 1..start + 1 + endrel].to_string();
            if code == "E0101" && !name.is_empty() {
                suggestion = suggest_name(&name, src);
            }
            token = Some(name);
        }
    }
    // "expected ';' but found 'printf'" points at the token that was found, not
    // at the missing one, which is often not on the line at all.
    if let Some(found) = quoted_after(&msg, "found '") {
        if !found.is_empty() {
            token = Some(found);
        }
    }
    let (col, span) = locate(Diag::source_line(src, line), token.as_deref(), code);
    // A library name that is simply missing its header is by far the most common
    // unknown identifier, so name the header instead of leaving the reader to
    // guess which include to add.
    let mut note = None;
    if code == "E0101" {
        if let Some(name) = token.clone() {
            if let Some(hdr) = header_of(&name) {
                note = Some(format!("'{}' is part of the C library; include <{}>", name, hdr));
            }
        }
    }
    Diag {
        code,
        line,
        col,
        span,
        msg,
        help,
        suggestion,
        note,
    }
}

/// Where a well-known C library name is declared. Only used to explain an
/// undefined identifier, never to invent a symbol that rcc does not provide.
fn header_of(name: &str) -> Option<&'static str> {
    match name {
        "printf" | "fprintf" | "sprintf" | "snprintf" | "puts" | "putchar" | "getchar" | "scanf"
        | "sscanf" | "fscanf" | "fopen" | "fclose" | "fread" | "fwrite" | "fseek" | "ftell"
        | "rewind" | "fgetc" | "fputc" | "fgets" | "fputs" | "remove" | "rename" | "perror"
        | "feof" | "fflush" => Some("stdio.h"),
        "malloc" | "calloc" | "realloc" | "free" | "atoi" | "atol" | "strtol" | "strtoul"
        | "exit" | "abort" | "getenv" | "system" | "qsort" | "abs" | "labs" => Some("stdlib.h"),
        "strlen" | "strcpy" | "strncpy" | "strcat" | "strncat" | "strcmp" | "strncmp" | "memcpy"
        | "memmove" | "memset" | "memcmp" | "strchr" | "strrchr" | "strstr" | "strdup" => {
            Some("string.h")
        }
        "unlink" => Some("unistd.h"),
        "_unlink" => Some("io.h"),
        "sqrt" | "pow" | "sin" | "cos" | "tan" | "fabs" | "floor" | "ceil" | "log" | "exp"
        | "fmod" => Some("math.h"),
        "time" | "clock" | "difftime" => Some("time.h"),
        "isalpha" | "isdigit" | "isspace" | "toupper" | "tolower" => Some("ctype.h"),
        "assert" => Some("assert.h"),
        "setjmp" | "longjmp" => Some("setjmp.h"),
        "errno" => Some("errno.h"),
        _ => None,
    }
}

fn quoted_after(msg: &str, needle: &str) -> Option<String> {
    let p = msg.find(needle)? + needle.len();
    let rest = &msg[p..];
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

/// Find the column (1-based, in characters) and the width of the span that the
/// caret should underline. The token quoted by the message wins; when it is not
/// on the line, punctuation diagnostics point just past the last character and
/// everything else falls back to the first non-space column.
fn locate(line_text: Option<&str>, token: Option<&str>, code: &str) -> (usize, usize) {
    let text = match line_text {
        Some(t) => t,
        None => return (0, 0),
    };
    let chars: Vec<char> = text.chars().collect();
    if let Some(tok) = token {
        if !tok.is_empty() {
            let t: Vec<char> = tok.chars().collect();
            let word = is_ident_start(t[0]);
            let mut i = 0usize;
            while i + t.len() <= chars.len() {
                if chars[i..i + t.len()] == t[..] {
                    let before_ok = !word || i == 0 || !is_ident_char(chars[i - 1]);
                    let after_ok =
                        !word || i + t.len() == chars.len() || !is_ident_char(chars[i + t.len()]);
                    if before_ok && after_ok {
                        return (i + 1, t.len());
                    }
                }
                i += 1;
            }
        }
    }
    if code == "E0201" || code == "E0202" || code == "E0203" || code == "E0204" {
        let mut end = chars.len();
        while end > 0 && chars[end - 1].is_whitespace() {
            end -= 1;
        }
        return (end + 1, 1);
    }
    let lead = chars
        .iter()
        .take_while(|c| c.is_whitespace())
        .count();
    if lead >= chars.len() {
        return (1, 1);
    }
    (lead + 1, 1)
}

impl Diag {
    /// ANSI color codes used only when coloring is enabled. Kept as raw escapes
    /// so the binary stays zero-dependency; the CJK purity check only counts
    /// CJK characters, these ASCII escapes are not counted.
    const RESET: &'static str = "\x1b[0m";
    const RED: &'static str = "\x1b[31m";
    const YELLOW: &'static str = "\x1b[33m";
    const CYAN: &'static str = "\x1b[36m";
    const GREEN: &'static str = "\x1b[32m";
    const BOLD_CYAN: &'static str = "\x1b[1;36m";
    const BOLD_RED: &'static str = "\x1b[1;31m";
    const BOLD_GREEN: &'static str = "\x1b[1;32m";

    fn paint(color: bool, code: &str, text: &str) -> String {
        if color {
            format!("{}{}{}", code, text, Self::RESET)
        } else {
            text.to_string()
        }
    }

    /// Extract the source line at the reported line number, if present.
    fn source_line(src: &str, line: usize) -> Option<&str> {
        if line == 0 {
            return None;
        }
        src.lines().nth(line - 1)
    }

    /// Paint the reported span inside the source line so the token that caused
    /// the diagnostic stands out from the rest of the text.
    fn highlight_line(line_text: &str, col: usize, span: usize, color: bool) -> String {
        if !color || col == 0 {
            return line_text.to_string();
        }
        let chars: Vec<char> = line_text.chars().collect();
        let start = col - 1;
        if start >= chars.len() {
            return line_text.to_string();
        }
        let end = std::cmp::min(start + std::cmp::max(span, 1), chars.len());
        let head: String = chars[..start].iter().collect();
        let mid: String = chars[start..end].iter().collect();
        let tail: String = chars[end..].iter().collect();
        format!(
            "{}{}{}{}{}",
            head,
            Self::BOLD_RED,
            mid,
            Self::RESET,
            tail
        )
    }

    /// Human readable form, one diagnostic per error. When `color` is false
    /// the output contains no ANSI escape sequences at all.
    ///
    /// Shape, with the offending token underlined and painted in the source
    /// line itself:
    ///
    /// ```text
    /// main.c:45:12: error[E0101]: undefined identifier 'unlink'
    ///    |
    /// 45 |         if(unlink(SAVE_FILE) == 0)
    ///    |            ^^^^^^
    ///    |
    ///    = help: did you mean '_unlink'?
    /// ```
    pub fn render(&self, file: &str, src: &str, color: bool) -> String {
        let mut s = String::new();
        let (level, level_color) = if self.msg.starts_with("warning") {
            ("warning", Self::YELLOW)
        } else {
            ("error", Self::BOLD_RED)
        };
        let mut body = self.msg.clone();
        if let Some(rest) = body.strip_prefix("warning:") {
            body = rest.trim().to_string();
        }
        if let Some(rest) = body.strip_prefix("error:") {
            body = rest.trim().to_string();
        }

        let mut head = String::new();
        if self.line > 0 {
            let loc = if self.col > 0 {
                format!("{}:{}:{}: ", file, self.line, self.col)
            } else {
                format!("{}:{}: ", file, self.line)
            };
            head.push_str(&Self::paint(color, Self::BOLD_CYAN, &loc));
        }
        head.push_str(&Self::paint(color, level_color, level));
        head.push_str(&format!(
            "{}: {}\n",
            Self::paint(color, level_color, &format!("[{}]", self.code)),
            body
        ));
        s.push_str(&head);

        if let Some(line_text) = Self::source_line(src, self.line) {
            let width = self.line.to_string().len();
            let pad = " ".repeat(width);
            let bar = Self::paint(color, Self::CYAN, "|");
            s.push_str(&format!("{} {}\n", pad, bar));
            s.push_str(&format!(
                "{} {} {}\n",
                Self::paint(
                    color,
                    Self::BOLD_CYAN,
                    &format!("{:>width$}", self.line, width = width)
                ),
                bar,
                Self::highlight_line(line_text, self.col, self.span, color)
            ));
            let spaces = " ".repeat(self.col.saturating_sub(1));
            let carets = "^".repeat(std::cmp::max(self.span, 1));
            s.push_str(&format!(
                "{} {} {}{}\n",
                pad,
                bar,
                spaces,
                Self::paint(color, Self::BOLD_RED, &carets)
            ));
            if self.suggestion.is_some() || !self.help.is_empty() {
                s.push_str(&format!("{} {}\n", pad, bar));
            }
        }

        if let Some(sug) = &self.suggestion {
            let tag = Self::paint(color, Self::BOLD_CYAN, "help");
            s.push_str(&format!(
                "{} = {}: did you mean '{}'?\n",
                " ".repeat(self.line.to_string().len().max(1) + 1),
                tag,
                Self::paint(color, Self::BOLD_GREEN, sug)
            ));
        }
        if !self.help.is_empty() {
            let tag = Self::paint(color, Self::BOLD_CYAN, "help");
            s.push_str(&format!(
                "{} = {}: {}\n",
                " ".repeat(self.line.to_string().len().max(1) + 1),
                tag,
                self.help
            ));
        }
        if let Some(note) = &self.note {
            let tag = Self::paint(color, Self::BOLD_CYAN, "note");
            s.push_str(&format!(
                "{} = {}: {}\n",
                " ".repeat(self.line.to_string().len().max(1) + 1),
                tag,
                note
            ));
        }
        s
    }

    /// Machine readable form used by --fix-json.
    pub fn render_json(&self, file: &str) -> String {
        let sug = match &self.suggestion {
            Some(v) => format!("\"{}\"", v),
            None => "null".to_string(),
        };
        format!(
            "{{\"file\":\"{}\",\"line\":{},\"column\":{},\"code\":\"{}\",\"message\":\"{}\",\"suggestion\":{}}}",
            file,
            self.line,
            self.col,
            self.code,
            self.msg.replace('"', "'"),
            sug
        )
    }
}

/// Apply the safe, local repairs a diagnostic knows how to make.
/// Returns the rewritten source and a description of what changed.
pub fn apply_fix(d: &Diag, src: &str) -> Option<(String, String)> {
    if d.line == 0 {
        return None;
    }
    let mut lines: Vec<String> = src.lines().map(|l| l.to_string()).collect();
    let idx = d.line - 1;
    if idx >= lines.len() {
        return None;
    }
    // 1. Unknown name: replace the whole-word occurrence on that line
    if d.code == "E0101" {
        let sug = d.suggestion.clone()?;
        let quoted_start = d.msg.find('\'')?;
        let quoted_end = d.msg[quoted_start + 1..].find('\'')? + quoted_start + 1;
        let bad = &d.msg[quoted_start + 1..quoted_end];
        let line = lines[idx].clone();
        let fixed = replace_word(&line, bad, &sug);
        if fixed == line {
            return None;
        }
        lines[idx] = fixed;
        return Some((
            join(&lines, src),
            format!("line {}: '{}' -> '{}'", d.line, bad, sug),
        ));
    }
    // 2. Missing semicolon: the parser notices it on the next token, so the
    // repair belongs at the end of the previous statement line
    if d.code == "E0201" {
        let mut k = idx;
        while k > 0 {
            k -= 1;
            let t = lines[k].trim_end().to_string();
            if t.trim().is_empty() || t.trim_start().starts_with("//") {
                continue;
            }
            if t.ends_with(';') || t.ends_with('{') || t.ends_with('}') || t.ends_with(',') {
                return None;
            }
            lines[k] = format!("{};", t);
            return Some((
                join(&lines, src),
                format!("line {}: added ';'", k + 1),
            ));
        }
        return None;
    }
    None
}

fn join(lines: &[String], src: &str) -> String {
    let mut out = lines.join("\n");
    if src.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn replace_word(line: &str, from: &str, to: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let target: Vec<char> = from.chars().collect();
    let mut out = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        if is_ident_start(chars[i]) {
            let start = i;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let at_start = start == 0 || !is_ident_char(chars[start - 1]);
            if word == from && at_start && word.chars().count() == target.len() {
                out.push_str(to);
            } else {
                out.push_str(&word);
            }
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}