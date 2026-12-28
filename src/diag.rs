// Diagnostics: stable codes, source locations, explanations and automatic
// fixes. The compiler proper reports plain messages; this module turns them
// into rustc/rust-analyzer style output without touching every call site.

pub struct Diag {
    pub code: &'static str,
    pub line: usize,
    pub msg: String,
    pub help: &'static str,
    pub suggestion: Option<String>,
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
    if code == "E0101" {
        if let Some(start) = msg.find('\'') {
            if let Some(end) = msg[start + 1..].find('\'') {
                let name = &msg[start + 1..start + 1 + end];
                suggestion = suggest_name(name, src);
            }
        }
    }
    Diag {
        code,
        line,
        msg,
        help,
        suggestion,
    }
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

    /// Human readable form, one diagnostic per error. When `color` is false
    /// the output contains no ANSI escape sequences at all.
    pub fn render(&self, file: &str, src: &str, color: bool) -> String {
        let mut s = String::new();
        let level = "error";
        if self.line > 0 {
            let loc = format!("{}:{}: ", file, self.line);
            s.push_str(&Self::paint(color, Self::BOLD_CYAN, &loc));
        }
        let level_painted = Self::paint(color, Self::RED, level);
        s.push_str(&format!("{}[{}]: {}\n", level_painted, self.code, self.msg));

        // Source snippet and caret under the first non-space column.
        if let Some(line_text) = Self::source_line(src, self.line) {
            let lead = line_text
                .chars()
                .take_while(|c| c.is_whitespace())
                .count();
            s.push_str(&format!("{}\n", line_text));
            let caret: String = format!("{:width$}^", "", width = lead);
            s.push_str(&format!("{}\n", Self::paint(color, Self::GREEN, &caret)));
        }

        if let Some(sug) = &self.suggestion {
            let tag = Self::paint(color, Self::CYAN, "help");
            s.push_str(&format!("  = {}: did you mean '{}'?\n", tag, sug));
        } else if !self.help.is_empty() {
            let tag = Self::paint(color, Self::CYAN, "help");
            s.push_str(&format!("  = {}: {}\n", tag, self.help));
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
            "{{\"file\":\"{}\",\"line\":{},\"code\":\"{}\",\"message\":\"{}\",\"suggestion\":{}}}",
            file,
            self.line,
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