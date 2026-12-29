// Lexing: source code -> token sequence
// Comments, line continuation, hex/octal/decimal numbers, char constants, string constants (with escapes)

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokKind {
    Ident,
    Num,
    Str,
    Punct,
    Eof,
}

#[derive(Clone, Debug)]
pub struct Token {
    pub kind: TokKind,
    pub text: String,
    pub val: i64,
    pub bytes: Vec<u8>,
    pub line: usize,
    pub at_bol: bool,
    pub space: bool,
    /// `u8'c'` character literal (C23: type unsigned char, not int).
    pub u8c: bool,
}

impl Token {
    pub fn eof(line: usize) -> Token {
        Token {
            kind: TokKind::Eof,
            text: String::new(),
            val: 0,
            bytes: vec![],
            line,
            at_bol: true,
            space: false,
            u8c: false,
        }
    }
    pub fn is(&self, s: &str) -> bool {
        self.text == s
    }
    pub fn is_ident(&self) -> bool {
        self.kind == TokKind::Ident
    }
}

/// Handle backslash line continuation
fn join_lines(s: &str) -> String {
    s.replace("\\\r\n", "").replace("\\\n", "")
}

const PUNCTS: &[&str] = &[
    "<<=", ">>=", "...", "==", "!=", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", "*=", "/=",
    "%=", "&=", "|=", "^=", "<<", ">>", "->", "##", "+", "-", "*", "/", "%", "(", ")", "{", "}",
    "[", "]", "<", ">", "=", "!", "&", "|", "^", "~", "?", ":", ";", ",", ".", "#", "@",
];

fn is_digit(c: char, base: u32) -> bool {
    match base {
        2 => c == '0' || c == '1',
        8 => ('0'..='7').contains(&c),
        10 => c.is_ascii_digit(),
        16 => c.is_ascii_hexdigit(),
        _ => false,
    }
}

/// Consume digits of `base`, allowing C23 `'` separators between digits.
/// Returns the digit characters (separators removed). A separator is only
/// legal when another digit of the same base follows it.
fn scan_digits(cs: &[char], i: &mut usize, base: u32) -> String {
    let start = *i;
    let mut any = false;
    while *i < cs.len() {
        let ch = cs[*i];
        if ch == '\'' && any && *i + 1 < cs.len() && is_digit(cs[*i + 1], base) {
            *i += 1;
            continue;
        }
        if is_digit(ch, base) {
            any = true;
            *i += 1;
        } else {
            break;
        }
    }
    cs[start..*i].iter().filter(|&&ch| ch != '\'').collect()
}

fn read_escape(cs: &[char], i: &mut usize, line: usize) -> Result<i64, String> {
    if *i >= cs.len() {
        return Err(format!("line {}: unexpected end of file in escape", line));
    }
    let c = cs[*i];
    *i += 1;
    let v = match c {
        'n' => 10,
        't' => 9,
        'r' => 13,
        '\\' => 92,
        '\'' => 39,
        '"' => 34,
        'a' => 7,
        'b' => 8,
        'f' => 12,
        'v' => 11,
        '0'..='7' => {
            let mut v = c as i64 - '0' as i64;
            let mut n = 1;
            while n < 3 && *i < cs.len() && ('0'..='7').contains(&cs[*i]) {
                v = v * 8 + cs[*i] as i64 - '0' as i64;
                *i += 1;
                n += 1;
            }
            v
        }
        'x' => {
            let mut v = 0i64;
            let mut n = 0;
            while *i < cs.len() && cs[*i].is_ascii_hexdigit() {
                v = v * 16 + (cs[*i] as u8 as char).to_digit(16).unwrap() as i64;
                *i += 1;
                n += 1;
            }
            if n == 0 {
                return Err(format!("line {}: \\x used with no hex digits", line));
            }
            v
        }
        other => other as i64,
    };
    Ok(v)
}

/// Parse a character literal starting at the opening quote; returns the value
/// and the index just past the closing quote.
fn read_char_literal(cs: &[char], i: usize, file: &str, line: usize) -> Result<(i64, usize), String> {
    let mut j = i + 1;
    if j >= cs.len() {
        return Err(format!("{}:{}: unterminated char literal", file, line));
    }
    let v = if cs[j] == '\\' {
        j += 1;
        read_escape(cs, &mut j, line)?
    } else {
        let v = cs[j] as i64;
        j += 1;
        v
    };
    if j >= cs.len() || cs[j] != '\'' {
        return Err(format!("{}:{}: unterminated char literal", file, line));
    }
    Ok((v, j + 1))
}

pub fn tokenize(input: &str, file: &str) -> Result<Vec<Token>, String> {
    let src = join_lines(input);
    let cs: Vec<char> = src.chars().collect();
    let mut toks: Vec<Token> = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut at_bol = true;
    let mut space = false;

    let mk = |kind: TokKind, text: String, val: i64, bytes: Vec<u8>, line: usize, at_bol: bool, space: bool| Token {
        kind,
        text,
        val,
        bytes,
        line,
        at_bol,
        space,
        u8c: false,
    };

    while i < cs.len() {
        let c = cs[i];
        if c == '\n' {
            i += 1;
            line += 1;
            at_bol = true;
            space = false;
            continue;
        }
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            space = true;
            continue;
        }
        // Line comment
        if c == '/' && i + 1 < cs.len() && cs[i + 1] == '/' {
            while i < cs.len() && cs[i] != '\n' {
                i += 1;
            }
            continue;
        }
        // Block comment
        if c == '/' && i + 1 < cs.len() && cs[i + 1] == '*' {
            i += 2;
            loop {
                if i + 1 >= cs.len() {
                    return Err(format!("{}:{}: unterminated block comment", file, line));
                }
                if cs[i] == '*' && cs[i + 1] == '/' {
                    i += 2;
                    break;
                }
                if cs[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            space = true;
            continue;
        }
        // C23 u8 character literal prefix (must be recognized before identifier scanning, otherwise u8 is treated as an identifier)
        if c == 'u' && i + 2 < cs.len() && cs[i + 1] == '8' && cs[i + 2] == '\'' {
            i += 2; // skip "u8"
            let (v, ni) = read_char_literal(&cs, i, file, line)?;
            i = ni;
            toks.push(mk(TokKind::Num, String::new(), v, vec![], line, at_bol, space));
            toks.last_mut().unwrap().u8c = true;
            at_bol = false;
            space = false;
            continue;
        }
        // Identifier
        if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            let s: String = cs[start..i].iter().collect();
            toks.push(mk(TokKind::Ident, s, 0, vec![], line, at_bol, space));
            at_bol = false;
            space = false;
            continue;
        }
        // Number
        if c.is_ascii_digit() {
            let start = i;
            let mut val: i64;
            let base = if c == '0' && i + 1 < cs.len() && (cs[i + 1] == 'x' || cs[i + 1] == 'X') {
                16
            } else if c == '0' && i + 1 < cs.len() && (cs[i + 1] == 'b' || cs[i + 1] == 'B') {
                2
            } else {
                10
            };
            if base != 10 {
                i += 2;
            }
            let digits = scan_digits(&cs, &mut i, base);
            if digits.is_empty() {
                let what = if base == 16 { "hex" } else { "binary" };
                return Err(format!("{}:{}: malformed {} literal", file, line, what));
            }
            val = match base {
                16 => u64::from_str_radix(&digits, 16)
                    .map(|u| u as i64)
                    .map_err(|_| format!("{}:{}: hex literal out of range", file, line))?,
                2 => u64::from_str_radix(&digits, 2)
                    .map(|u| u as i64)
                    .map_err(|_| format!("{}:{}: binary literal out of range", file, line))?,
                _ => {
                    if digits.len() > 1 && digits.starts_with('0') {
                        u64::from_str_radix(&digits[1..], 8)
                            .map(|u| u as i64)
                            .map_err(|_| {
                                format!("{}:{}: malformed octal literal '{}'", file, line, digits)
                            })?
                    } else {
                        digits.parse::<u64>()
                            .map(|u| u as i64)
                            .map_err(|_| {
                                format!("{}:{}: integer literal out of range '{}'", file, line, digits)
                            })?
                    }
                }
            };
            // Floating-point literal: 1.5 / 1. / 1e9 / 1.5e-3
            let mut is_float = false;
            if i < cs.len() && cs[i] == '.' && (i + 1 >= cs.len() || cs[i + 1].is_ascii_digit()) {
                is_float = true;
            } else if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') {
                let mut k = i + 1;
                if k < cs.len() && (cs[k] == '+' || cs[k] == '-') {
                    k += 1;
                }
                if k < cs.len() && cs[k].is_ascii_digit() {
                    is_float = true;
                }
            }
            if is_float {
                if i < cs.len() && cs[i] == '.' {
                    i += 1;
                    let _ = scan_digits(&cs, &mut i, 10);
                }
                if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') {
                    i += 1;
                    if i < cs.len() && (cs[i] == '+' || cs[i] == '-') {
                        i += 1;
                    }
                    let _ = scan_digits(&cs, &mut i, 10);
                }
                while i < cs.len() && matches!(cs[i], 'f' | 'F' | 'l' | 'L') {
                    i += 1;
                }
                let text: String = cs[start..i].iter().collect();
                toks.push(mk(TokKind::Num, text, 0, vec![], line, at_bol, space));
                at_bol = false;
                space = false;
                continue;
            }
            // Legal suffix u/U/l/L
            while i < cs.len() && matches!(cs[i], 'u' | 'U' | 'l' | 'L') {
                i += 1;
            }
            // pp-number lenient scan: collect the remaining letters/digits/./_ as a preprocessing number first,
            // and defer validation of illegal suffixes to the expression integer literal evaluation path.
            while i < cs.len()
                && (cs[i].is_ascii_alphanumeric() || cs[i] == '.' || cs[i] == '_')
            {
                i += 1;
            }
            let text: String = cs[start..i].iter().collect();
            toks.push(mk(TokKind::Num, text, val, vec![], line, at_bol, space));
            at_bol = false;
            space = false;
            continue;
        }
        // Character constant
        if c == '\'' {
            let (v, ni) = read_char_literal(&cs, i, file, line)?;
            i = ni;
            toks.push(mk(TokKind::Num, String::new(), v, vec![], line, at_bol, space));
            at_bol = false;
            space = false;
            continue;
        }
        // String constant
        if c == '"' {
            i += 1;
            let mut bytes: Vec<u8> = Vec::new();
            loop {
                if i >= cs.len() {
                    return Err(format!("{}:{}: unterminated string literal", file, line));
                }
                let ch = cs[i];
                if ch == '"' {
                    i += 1;
                    break;
                }
                if ch == '\n' {
                    return Err(format!("{}:{}: newline in string literal", file, line));
                }
                if ch == '\\' {
                    i += 1;
                    let v = read_escape(&cs, &mut i, line)?;
                    bytes.push(v as u8);
                } else {
                    let mut buf = [0u8; 4];
                    let s = ch.encode_utf8(&mut buf);
                    bytes.extend_from_slice(s.as_bytes());
                    i += 1;
                }
            }
            toks.push(mk(TokKind::Str, String::new(), 0, bytes, line, at_bol, space));
            at_bol = false;
            space = false;
            continue;
        }
        // Floating-point literal starting with a dot: .5 / .25e3
        if c == '.' && i + 1 < cs.len() && cs[i + 1].is_ascii_digit() {
            let start = i;
            i += 1;
            let _ = scan_digits(&cs, &mut i, 10);
            if i < cs.len() && (cs[i] == 'e' || cs[i] == 'E') {
                i += 1;
                if i < cs.len() && (cs[i] == '+' || cs[i] == '-') {
                    i += 1;
                }
                let _ = scan_digits(&cs, &mut i, 10);
            }
            while i < cs.len() && matches!(cs[i], 'f' | 'F' | 'l' | 'L') {
                i += 1;
            }
            let text: String = cs[start..i].iter().collect();
            toks.push(mk(TokKind::Num, text, 0, vec![], line, at_bol, space));
            at_bol = false;
            space = false;
            continue;
        }
        // Punctuation
        let mut matched = false;
        for p in PUNCTS {
            let pc: Vec<char> = p.chars().collect();
            if i + pc.len() <= cs.len() && cs[i..i + pc.len()] == pc[..] {
                toks.push(mk(TokKind::Punct, (*p).to_string(), 0, vec![], line, at_bol, space));
                i += pc.len();
                at_bol = false;
                space = false;
                matched = true;
                break;
            }
        }
        if matched {
            continue;
        }
        // The x86 assembly operand prefix '$' appears in asm template/macro paste leftover tokens:
        // the lexer tolerates and skips it, without aborting compilation here.
        if c == '$' {
            i += 1;
            space = true;
            continue;
        }
        return Err(format!("{}:{}: invalid character '{}'", file, line, c));
    }

    toks.push(Token::eof(line));
    Ok(toks)
}

fn split_args(toks: &[Token], open: usize) -> Option<(Vec<Vec<Token>>, usize)> {
    let mut depth = 0i32;
    let mut cur: Vec<Token> = Vec::new();
    let mut out: Vec<Vec<Token>> = Vec::new();
    let mut j = open;
    while j < toks.len() {
        let tk = &toks[j];
        if tk.is("(") || tk.is("[") || tk.is("{") {
            depth += 1;
            if depth > 1 {
                cur.push(tk.clone());
            }
        } else if tk.is(")") || tk.is("]") || tk.is("}") {
            depth -= 1;
            if depth == 0 {
                out.push(cur);
                return Some((out, j + 1));
            }
            cur.push(tk.clone());
        } else if tk.is(",") && depth == 1 {
            out.push(cur);
            cur = Vec::new();
        } else {
            cur.push(tk.clone());
        }
        j += 1;
    }
    None
}

pub fn host_normalize(toks: Vec<Token>) -> Vec<Token> {
    fn skip_group(toks: &[Token], mut j: usize) -> usize {
        if j < toks.len() && toks[j].is("(") {
            let mut depth = 0i32;
            while j < toks.len() {
                if toks[j].is("(") {
                    depth += 1;
                } else if toks[j].is(")") {
                    depth -= 1;
                    if depth == 0 {
                        return j + 1;
                    }
                }
                j += 1;
            }
        }
        j
    }
    fn renamed(t: &Token, to: &str) -> Token {
        let mut c = t.clone();
        c.text = to.to_string();
        c
    }
    let mut out: Vec<Token> = Vec::with_capacity(toks.len());
    let mut i = 0usize;
    while i < toks.len() {
        let t = &toks[i];
        i += 1;
        if t.kind != TokKind::Ident {
            out.push(t.clone());
            continue;
        }
        if t.text == "__va_start" && i < toks.len() && toks[i].is("(") {
            if let Some((args, next)) = split_args(&toks, i) {
                let call = args.len() == 2 && args[0].first().map(|a| a.is("&")).unwrap_or(false);
                if call {
                    for s in ["(", "*", "(", "char", "*", "*", ")"] {
                        out.push(renamed(t, s));
                    }
                    for a in &args[0] {
                        out.push(a.clone());
                    }
                    for s in ["=", "(", "char", "*", ")", "&"] {
                        out.push(renamed(t, s));
                    }
                    for a in &args[1] {
                        out.push(a.clone());
                    }
                    out.push(renamed(t, "+"));
                    let mut num = t.clone();
                    num.kind = TokKind::Num;
                    num.text = "8".to_string();
                    num.val = 8;
                    out.push(num);
                    out.push(renamed(t, ")"));
                    i = next;
                    continue;
                }
            }
        }
        match t.text.as_str() {            "__cdecl" | "_cdecl" | "__stdcall" | "_stdcall" | "__fastcall" | "__thiscall"
            | "__vectorcall" | "__w64" | "__unaligned" | "__ptr32" | "__ptr64" | "__sptr"
            | "__uptr" | "__clrcall" | "__based" | "__far" | "__near" => {}
            "__forceinline" | "__inline" | "__inline__" => out.push(renamed(t, "inline")),
            "__restrict" | "__restrict__" => out.push(renamed(t, "restrict")),
            "__declspec" | "__pragma" | "__attribute__" | "__attribute" | "_Pragma"
            | "__assume" => {
                i = skip_group(&toks, i);
            }
            "__int8" => out.push(renamed(t, "char")),
            "__int16" => out.push(renamed(t, "short")),
            "__int32" => out.push(renamed(t, "int")),
            "__int64" => {
                out.push(renamed(t, "long"));
                out.push(renamed(t, "long"));
            }
            _ => out.push(t.clone()),
        }
    }
    out
}
