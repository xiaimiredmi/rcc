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
    /// Short text printed after the carets, the way rustc labels a span.
    pub label: Option<&'static str>,
    /// Concrete edit the reader can make, in imperative form.
    pub fix: Option<String>,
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
    if m.contains("cannot be evaluated") && m.contains("#if") {
        return (
            "E0504",
            "the #if expression calls a macro that is not defined",
        );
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
        "E0504" => {
            "A #if expression calls a name that expands to nothing, and C has no\n\
             definition to fall back on. Either define the macro before the #if,\n\
             or test it with #ifdef so an absent macro is not an error."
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
    // One or two character names match too many unrelated identifiers to be
    // worth printing, and rustc stays quiet there as well.
    if name.len() < 3 {
        return None;
    }
    let mut best: Option<(usize, String)> = None;
    for cand in identifiers(src) {
        if cand == name || cand.len() < 3 {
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
    let (mut line, msg) = split(raw);
    let (code, help) = code_of(&msg);
    let mut suggestion = None;
    let mut token: Option<String> = None;
    // A missing header is reported without a location by the preprocessor, so
    // look the directive up in the source to point at the line that asked for it.
    if code == "E0502" {
        if let Some(name) = include_name(&msg) {
            if line == 0 {
                for (i, t) in src.lines().enumerate() {
                    if t.contains("include") && t.contains(&name) {
                        line = i + 1;
                        break;
                    }
                }
            }
            token = Some(name);
        }
    }
    if let Some(start) = msg.find('\'') {
        if let Some(endrel) = msg[start + 1..].find('\'') {
            let name = msg[start + 1..start + 1 + endrel].to_string();
            if code == "E0101" && !name.is_empty() {
                suggestion = suggest_name(&name, src);
            }
            if code == "E0304" && !name.is_empty() {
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
                if src.contains(&format!("#include <{}>", hdr))
                    || src.contains(&format!("#include \"{}\"", hdr))
                {
                    note = Some(format!(
                        "<{}> is already included, so its declaration did not reach this file; \
                         check for a parse error above",
                        hdr
                    ));
                } else if let Some(alias) = alt_spelling(&name) {
                    note = Some(format!(
                        "'{}' is the POSIX spelling; include <{}>, or call '{}' from <io.h> \
                         when the program is built against the Microsoft C runtime",
                        name, hdr, alias
                    ));
                } else {
                    note = Some(format!("'{}' is part of the C library; include <{}>", name, hdr));
                }
            }
        }
    }
    let fix = fix_hint(code, &msg, token.as_deref(), line, &suggestion, src);
    Diag {
        code,
        line,
        col,
        span,
        msg,
        help,
        suggestion,
        note,
        label: label_of(code),
        fix,
    }
}

/// The short tag printed after the carets, mirroring rustc's span labels.
fn label_of(code: &str) -> Option<&'static str> {
    Some(match code {
        "E0101" => "not found in this scope",
        "E0102" => "unresolved at link time",
        "E0103" => "redeclared here",
        "E0104" => "called without a prototype",
        "E0201" => "expected ';' here",
        "E0202" => "expected a closing bracket",
        "E0203" => "expected '}'",
        "E0204" => "unexpected token",
        "E0206" => "no enclosing loop or switch",
        "E0301" => "type mismatch",
        "E0302" => "not a constant expression",
        "E0303" => "unusable array size",
        "E0304" => "no such field",
        "E0305" => "void function returns a value",
        "E0306" => "pointer width mismatch",
        "E0400" => "not implemented for this target",
        "E0501" => "unterminated literal",
        "E0502" => "header not found",
        "E0503" => "invalid token",
        "E0504" => "macro not defined",
        _ => return None,
    })
}

/// The last line before `line` that holds something other than a blank line or
/// a comment. Used when the parser only notices a problem on the token after
/// the one that is actually wrong.
fn prev_code_line(src: &str, line: usize) -> Option<usize> {
    let lines: Vec<&str> = src.lines().collect();
    let mut k = if line > 1 { line - 1 } else { 0 };
    while k > 0 {
        let t = lines[k - 1].trim();
        if t.is_empty() || t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
            k -= 1;
            continue;
        }
        return Some(k);
    }
    None
}

/// Line of the innermost `{` that has no matching `}` above `upto`.
fn open_brace_line(src: &str, upto: usize) -> Option<usize> {
    let mut stack: Vec<usize> = Vec::new();
    let mut in_str: Option<char> = None;
    let mut in_line_comment = false;
    let mut in_block_comment = false;
    let mut prev = ' ';
    for (i, line) in src.lines().enumerate() {
        if i + 1 > upto {
            break;
        }
        in_line_comment = false;
        let chars: Vec<char> = line.chars().collect();
        let mut j = 0usize;
        while j < chars.len() {
            let c = chars[j];
            if in_line_comment {
                break;
            }
            if in_block_comment {
                if c == '*' && chars.get(j + 1) == Some(&'/') {
                    in_block_comment = false;
                    j += 1;
                }
                j += 1;
                continue;
            }
            if let Some(q) = in_str {
                if c == '\\' {
                    j += 2;
                    continue;
                }
                if c == q {
                    in_str = None;
                }
                j += 1;
                continue;
            }
            if c == '/' && chars.get(j + 1) == Some(&'/') {
                in_line_comment = true;
                break;
            }
            if c == '/' && chars.get(j + 1) == Some(&'*') {
                in_block_comment = true;
                j += 2;
                continue;
            }
            if c == '"' || c == '\'' {
                in_str = Some(c);
                j += 1;
                continue;
            }
            if c == '{' {
                stack.push(i + 1);
            } else if c == '}' {
                stack.pop();
            }
            prev = c;
            j += 1;
        }
    }
    let _ = prev;
    stack.pop()
}

/// One imperative sentence describing the edit that would silence the error,
/// when the compiler has enough information to name it.
fn fix_hint(
    code: &str,
    msg: &str,
    token: Option<&str>,
    line: usize,
    suggestion: &Option<String>,
    src: &str,
) -> Option<String> {
    match code {
        "E0101" => {
            if let (Some(bad), Some(good)) = (token, suggestion.as_deref()) {
                return Some(format!("replace '{}' with '{}' on line {}", bad, good, line));
            }
            if let Some(name) = token {
                if let Some(hdr) = header_of(name) {
                    return Some(format!(
                        "add #include <{}> above the first use of '{}'",
                        hdr, name
                    ));
                }
                let line_text = src.lines().nth(line.saturating_sub(1)).unwrap_or("");
                let called = line_text.contains(&format!("{}(", name));
                return Some(if called {
                    format!(
                        "declare '{}' above line {} with a prototype, or include the header \
                         that declares it",
                        name, line
                    )
                } else {
                    format!(
                        "declare '{}' before line {} as a variable, a parameter or a field",
                        name, line
                    )
                });
            }
            None
        }
        "E0201" => prev_code_line(src, line)
            .map(|k| format!("add ';' at the end of line {}", k)),
        "E0202" => {
            let expected = quoted_after(msg, "expected '").unwrap_or_default();
            if expected.is_empty() {
                Some(format!("balance the brackets opened before line {}", line))
            } else {
                Some(format!("insert the missing '{}' on line {}", expected, line))
            }
        }
        "E0203" => open_brace_line(src, line)
            .map(|k| format!("add '}}' to close the block opened on line {}", k))
            .or_else(|| Some("add the missing '}' at the end of the file".to_string())),
        "E0104" => token.map(|name| {
            format!(
                "declare '{}' above line {} (a prototype such as 'int {}(void);' \
                 when it takes no arguments)",
                name, line, name
            )
        }),
        "E0502" => {
            let name = include_name(msg).unwrap_or_default();
            if name.is_empty() {
                Some("pass -I<dir> so the preprocessor can find the header".to_string())
            } else {
                Some(format!(
                    "pass -I<dir> for the directory that holds {}, or correct the file name",
                    name
                ))
            }
        }
        "E0306" => Some(
            "declare the variable with the exact type the prototype names, or cast at the call"
                .to_string(),
        ),
        "E0504" => Some(
            "define the macro before this #if, or wrap the test in #ifdef".to_string(),
        ),
        "E0301" => Some("add an explicit cast where the conversion is intended".to_string()),
        "E0303" => Some("give the array a positive constant size".to_string()),
        "E0304" => {
            if suggestion.is_some() {
                None
            } else {
                Some("check the field name against the definition of the struct".to_string())
            }
        }
        "E0503" => Some("delete the stray character or fix the literal".to_string()),
        _ => None,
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

/// Microsoft spelling of a POSIX libc function, when the two names differ only
/// by the leading underscore the CRT reserves for non-standard extensions.
fn alt_spelling(name: &str) -> Option<&'static str> {
    Some(match name {
        "unlink" => "_unlink",
        "access" => "_access",
        "open" => "_open",
        "close" => "_close",
        "read" => "_read",
        "write" => "_write",
        "lseek" => "_lseek",
        "dup" => "_dup",
        "dup2" => "_dup2",
        "chmod" => "_chmod",
        "chdir" => "_chdir",
        "getcwd" => "_getcwd",
        "mkdir" => "_mkdir",
        "rmdir" => "_rmdir",
        "isatty" => "_isatty",
        "fileno" => "_fileno",
        "fdopen" => "_fdopen",
        _ => return None,
    })
}

/// Header name carried by a "cannot find include file <name>" message.
fn include_name(msg: &str) -> Option<String> {
    if let Some(p) = msg.find('<') {
        if let Some(e) = msg[p + 1..].find('>') {
            let n = &msg[p + 1..p + 1 + e];
            if !n.is_empty() {
                return Some(n.to_string());
            }
        }
    }
    if let Some(p) = msg.find('"') {
        if let Some(e) = msg[p + 1..].find('"') {
            let n = &msg[p + 1..p + 1 + e];
            if !n.is_empty() {
                return Some(n.to_string());
            }
        }
    }
    None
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
/// Mark every character that sits inside a string literal, a character literal
/// or a comment on one source line. `locate()` uses it so a caret never lands
/// on text that is not code.
fn literal_mask(chars: &[char]) -> Vec<bool> {
    let mut mask = vec![false; chars.len()];
    let mut i = 0usize;
    let mut state = 0u8; // 0 code, 1 string, 2 char, 3 block comment
    while i < chars.len() {
        let c = chars[i];
        match state {
            0 => {
                if c == '"' {
                    state = 1;
                    mask[i] = true;
                } else if c == '\'' {
                    state = 2;
                    mask[i] = true;
                } else if c == '/' && chars.get(i + 1) == Some(&'/') {
                    for m in mask.iter_mut().skip(i) {
                        *m = true;
                    }
                    return mask;
                } else if c == '/' && chars.get(i + 1) == Some(&'*') {
                    state = 3;
                    mask[i] = true;
                }
            }
            1 | 2 => {
                mask[i] = true;
                if c == '\\' {
                    if i + 1 < chars.len() {
                        mask[i + 1] = true;
                    }
                    i += 2;
                    continue;
                }
                if (state == 1 && c == '"') || (state == 2 && c == '\'') {
                    state = 0;
                }
            }
            _ => {
                mask[i] = true;
                if c == '*' && chars.get(i + 1) == Some(&'/') {
                    mask[i + 1] = true;
                    state = 0;
                    i += 2;
                    continue;
                }
            }
        }
        i += 1;
    }
    mask
}

fn locate(line_text: Option<&str>, token: Option<&str>, code: &str) -> (usize, usize) {    let text = match line_text {
        Some(t) => t,
        None => return (0, 0),
    };
    let chars: Vec<char> = text.chars().collect();
    if let Some(tok) = token {
        if !tok.is_empty() {
            let t: Vec<char> = tok.chars().collect();
            let word = is_ident_start(t[0]);
            // Text inside a string literal, a character literal or a comment is
            // not the token the parser saw, so a name that merely appears in a
            // format string must not be underlined.
            let quoted = literal_mask(&chars);
            let mut i = 0usize;
            while i + t.len() <= chars.len() {
                if chars[i..i + t.len()] == t[..] {
                    let before_ok = !word || i == 0 || !is_ident_char(chars[i - 1]);
                    let after_ok =
                        !word || i + t.len() == chars.len() || !is_ident_char(chars[i + t.len()]);
                    if before_ok && after_ok && !quoted[i] {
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
    const BOLD: &'static str = "\x1b[1m";
    const BOLD_RED: &'static str = "\x1b[1;31m";
    const BOLD_GREEN: &'static str = "\x1b[1;32m";
    const BOLD_YELLOW: &'static str = "\x1b[1;33m";
    const BOLD_BLUE: &'static str = "\x1b[1;34m";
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

    /// Expand tabs so carets line up with the printed code, and keep the
    /// display column of every source character.
    fn snippet(line_text: &str) -> (String, Vec<usize>) {
        let mut disp = String::new();
        let mut widths: Vec<usize> = Vec::new();
        let mut col = 0usize;
        for c in line_text.chars() {
            widths.push(col);
            if c == '\t' {
                disp.push_str("    ");
                col += 4;
            } else {
                disp.push(c);
                col += 1;
            }
        }
        widths.push(col);
        (disp, widths)
    }

    /// Paint the reported span inside the source line so the token that caused
    /// the diagnostic stands out from the rest of the text.
    fn highlight_span(disp: &str, start: usize, end: usize, color: bool) -> String {
        if !color {
            return disp.to_string();
        }
        let chars: Vec<char> = disp.chars().collect();
        let start = std::cmp::min(start, chars.len());
        let end = std::cmp::min(std::cmp::max(end, start), chars.len());
        let head: String = chars[..start].iter().collect();
        let mid: String = chars[start..end].iter().collect();
        let tail: String = chars[end..].iter().collect();
        format!("{}{}{}{}{}", head, Self::BOLD_RED, mid, Self::RESET, tail)
    }

    /// Human readable form, one diagnostic per error. When `color` is false the
    /// output contains no ANSI escape sequences at all.
    ///
    /// The shape follows rustc: the level and the code first, an arrow with
    /// file:line:column, the source line behind a numbered gutter, carets under
    /// the offending token with a short label, then the notes and the edit that
    /// would fix it.
    ///
    /// ```text
    /// error[E0101]: undefined identifier 'unlink'
    ///  --> main.c:45:12
    ///    |
    /// 45 |         if(unlink(SAVE_FILE) == 0)
    ///    |            ^^^^^^ not found in this scope
    ///    |
    ///    = help: did you mean '_unlink'?
    ///    = help: replace 'unlink' with '_unlink' on line 45
    ///    = note: 'unlink' is part of the C library; include <unistd.h>
    /// ```
    pub fn render(&self, file: &str, src: &str, color: bool) -> String {
        let mut s = String::new();
        let warning = self.msg.starts_with("warning");
        let (level, level_color) = if warning {
            ("warning", Self::BOLD_YELLOW)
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

        s.push_str(&Self::paint(color, level_color, level));
        s.push_str(&Self::paint(color, level_color, &format!("[{}]", self.code)));
        s.push_str(": ");
        s.push_str(&Self::paint(color, Self::BOLD, &body));
        s.push('\n');

        let width = if self.line > 0 {
            self.line.to_string().len()
        } else {
            1
        };
        let bar = Self::paint(color, Self::BOLD_BLUE, "|");
        let blank = " ".repeat(width + 1);

        if self.line > 0 {
            let loc = if self.col > 0 {
                format!("{}:{}:{}", file, self.line, self.col)
            } else {
                format!("{}:{}", file, self.line)
            };
            s.push_str(&format!(
                "{}{} {}\n",
                " ".repeat(width),
                Self::paint(color, Self::BOLD_BLUE, "-->"),
                Self::paint(color, Self::BOLD, &loc)
            ));
        }

        if let Some(line_text) = Self::source_line(src, self.line) {
            let (disp, widths) = Self::snippet(line_text);
            let nchars = widths.len() - 1;
            let start_char = if self.col > 0 {
                std::cmp::min(self.col - 1, nchars)
            } else {
                0
            };
            let end_char = std::cmp::min(start_char + std::cmp::max(self.span, 1), nchars);
            let dstart = widths[start_char];
            let dend = if end_char > start_char {
                widths[end_char]
            } else {
                dstart + 1
            };
            let marked = Self::highlight_span(&disp, dstart, dend, color);
            s.push_str(&format!("{} {}\n", blank, bar));
            s.push_str(&format!(
                "{} {} {}\n",
                Self::paint(
                    color,
                    Self::BOLD_BLUE,
                    &format!("{:>width$}", self.line, width = width)
                ),
                bar,
                marked
            ));
            let carets = "^".repeat(std::cmp::max(dend - dstart, 1));
            let mut tail = Self::paint(color, Self::BOLD_RED, &carets);
            if let Some(label) = self.label {
                tail.push(' ');
                tail.push_str(&Self::paint(color, Self::BOLD_RED, label));
            }
            s.push_str(&format!(
                "{} {} {}{}\n",
                blank,
                bar,
                " ".repeat(dstart),
                tail
            ));
        }

        let mut any = false;
        let show_help = !self.help.is_empty() && self.fix.is_none() && self.suggestion.is_none();
        if self.suggestion.is_some() || self.fix.is_some() || self.note.is_some() || show_help {
            any = true;
        }
        if any {
            s.push_str(&format!("{} {}\n", blank, bar));
        }
        let tag_help = Self::paint(color, Self::BOLD_CYAN, "help");
        let tag_note = Self::paint(color, Self::BOLD_CYAN, "note");
        if let Some(sug) = &self.suggestion {
            s.push_str(&format!(
                "{} = {}: did you mean '{}'?\n",
                blank,
                tag_help,
                Self::paint(color, Self::BOLD_GREEN, sug)
            ));
        }
        if let Some(fix) = &self.fix {
            s.push_str(&format!("{} = {}: {}\n", blank, tag_help, fix));
        }
        if let Some(note) = &self.note {
            s.push_str(&format!("{} = {}: {}\n", blank, tag_note, note));
        }
        if show_help {
            s.push_str(&format!("{} = {}: {}\n", blank, tag_help, self.help));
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