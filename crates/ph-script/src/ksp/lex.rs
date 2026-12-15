//! The KSP lexer and the preprocessor pass (ksp.md §1.1 and Part 6).
//!
//! Lines are **file lines**: comments, `...` joins, dropped preprocessor blocks and CRLF
//! endings never shift them.

use super::CompileError;

/// One token.
#[derive(Clone, Debug, PartialEq)]
pub enum Tok {
    /// A variable: its type prefix (`$ % ~ ? @ !`) and its name.
    Var(char, String),
    /// A bare word: a keyword, a command, a function or a widget kind.
    Word(String),
    Int(i64),
    Real(f64),
    Str(String),
    LParen,
    RParen,
    LBrack,
    RBrack,
    Comma,
    Assign,
    Plus,
    Minus,
    Star,
    Slash,
    Amp,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    BitAnd,
    BitOr,
    BitXor,
    BitNot,
    Newline,
    Eof,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub line: u32,
}

/// What the preprocessor did: the kept text (dropped lines blanked, so lines stay) and the
/// directives and symbols it met, with their first line (logged once as approximated).
pub struct Preprocessed {
    pub text: String,
    pub directives: Vec<(String, u32)>,
}

const DIRECTIVES: &[&str] = &[
    "SET_CONDITION",
    "RESET_CONDITION",
    "USE_CODE_IF",
    "USE_CODE_IF_NOT",
    "END_USE_CODE",
];

/// The preprocessor (ksp.md Part 6, Beast decision): a text pass in source order. Symbols
/// are set only by `SET_CONDITION` lines earlier in this script; a block whose condition
/// fails is blanked. Directive lines are blanked too.
pub fn preprocess(src: &str) -> Result<Preprocessed, CompileError> {
    let mut symbols: Vec<String> = Vec::new();
    // per open block: whether it keeps its lines
    let mut blocks: Vec<(bool, u32)> = Vec::new();
    let mut directives: Vec<(String, u32)> = Vec::new();
    let mut text = String::with_capacity(src.len());
    for (i, raw) in src.split('\n').enumerate() {
        let line = i as u32 + 1;
        if i > 0 {
            text.push('\n');
        }
        let t = raw.trim();
        let upper: String = t
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect::<String>()
            .to_ascii_uppercase();
        let keep = blocks.iter().all(|b| b.0);
        if DIRECTIVES.contains(&upper.as_str()) {
            if !directives.iter().any(|d| d.0 == upper) {
                directives.push((upper.clone(), line));
            }
            let rest = t[upper.len()..].trim();
            let sym = || -> Result<String, CompileError> {
                let inner = rest
                    .strip_prefix('(')
                    .and_then(|r| r.split(')').next())
                    .map(|s| s.trim().to_string())
                    .filter(|s| {
                        !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                    })
                    .ok_or_else(|| {
                        CompileError::new(
                            line,
                            format!("{upper} needs a condition symbol in parentheses"),
                        )
                    })?;
                Ok(inner.to_ascii_uppercase())
            };
            match upper.as_str() {
                "SET_CONDITION" => {
                    let s = sym()?;
                    if s.starts_with("NO_SYS_SCRIPT_") && !directives.iter().any(|d| d.0 == s) {
                        directives.push((s.clone(), line));
                    }
                    if keep && !symbols.contains(&s) {
                        symbols.push(s);
                    }
                }
                "RESET_CONDITION" => {
                    let s = sym()?;
                    if keep {
                        symbols.retain(|x| *x != s);
                    }
                }
                "USE_CODE_IF" => {
                    let s = sym()?;
                    blocks.push((symbols.contains(&s), line));
                }
                "USE_CODE_IF_NOT" => {
                    let s = sym()?;
                    blocks.push((!symbols.contains(&s), line));
                }
                _ => {
                    if blocks.pop().is_none() {
                        return Err(CompileError::new(line, "END_USE_CODE without USE_CODE_IF"));
                    }
                }
            }
            continue;
        }
        if keep {
            text.push_str(raw);
        }
    }
    if let Some((_, line)) = blocks.last() {
        return Err(CompileError::new(*line, "USE_CODE_IF without END_USE_CODE"));
    }
    Ok(Preprocessed { text, directives })
}

/// Splits `src` into tokens. Newlines separate statements; `...` at the end of a line joins
/// the next; `{ … }` comments may span lines and do not nest.
pub fn lex(src: &str) -> Result<Vec<Token>, CompileError> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 1u32;
    let push = |out: &mut Vec<Token>, tok, line| out.push(Token { tok, line });
    while i < b.len() {
        let c = b[i];
        match c {
            b'\n' => {
                push(&mut out, Tok::Newline, line);
                line += 1;
                i += 1;
            }
            b' ' | b'\t' | b'\r' | 0x0c => i += 1,
            b'{' => {
                let start = line;
                i += 1;
                loop {
                    if i >= b.len() {
                        return Err(CompileError::new(
                            start,
                            "this comment is never closed (a `{` with no `}`)",
                        ));
                    }
                    if b[i] == b'}' {
                        i += 1;
                        break;
                    }
                    if b[i] == b'\n' {
                        // a comment spanning lines still ends the statement before it
                        push(&mut out, Tok::Newline, line);
                        line += 1;
                    }
                    i += 1;
                }
            }
            b'"' => {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && b[j] != b'"' && b[j] != b'\n' {
                    j += 1;
                }
                if j >= b.len() || b[j] != b'"' {
                    return Err(CompileError::new(
                        line,
                        "this string is never closed (a `\"` with no end on its line)",
                    ));
                }
                push(
                    &mut out,
                    Tok::Str(String::from_utf8_lossy(&b[start..j]).into_owned()),
                    line,
                );
                i = j + 1;
            }
            b'.' => {
                if b[i..].starts_with(b"...") {
                    // a continuation: only blanks may follow on this line
                    let mut j = i + 3;
                    while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r') {
                        j += 1;
                    }
                    if j < b.len() && b[j] == b'{' {
                        // a comment after the dots: skip it, it must close on this line
                        while j < b.len() && b[j] != b'}' && b[j] != b'\n' {
                            j += 1;
                        }
                        if j < b.len() && b[j] == b'}' {
                            j += 1;
                        }
                        while j < b.len() && matches!(b[j], b' ' | b'\t' | b'\r') {
                            j += 1;
                        }
                    }
                    if j < b.len() && b[j] != b'\n' {
                        return Err(CompileError::new(line, "`...` must end its line"));
                    }
                    if j < b.len() {
                        line += 1;
                        j += 1;
                    }
                    i = j;
                    continue;
                }
                let word: String = b[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .map(|c| c.to_ascii_lowercase() as char)
                    .collect();
                let end = i + 1 + word.len();
                let tok = match word.as_str() {
                    "and" => Tok::BitAnd,
                    "or" => Tok::BitOr,
                    "xor" => Tok::BitXor,
                    "not" => Tok::BitNot,
                    _ => return Err(CompileError::new(line, "unexpected `.`")),
                };
                if end >= b.len() || b[end] != b'.' {
                    return Err(CompileError::new(
                        line,
                        format!("`.{word}.` needs its closing dot"),
                    ));
                }
                push(&mut out, tok, line);
                i = end + 1;
            }
            b'0'..=b'9' => {
                let (tok, n) = number(&b[i..], line)?;
                push(&mut out, tok, line);
                i += n;
            }
            b'$' | b'%' | b'~' | b'?' | b'@' | b'!' => {
                let name: String = b[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                    .map(|c| *c as char)
                    .collect();
                if name.is_empty() {
                    return Err(CompileError::new(
                        line,
                        format!("`{}` must be followed by a variable name", c as char),
                    ));
                }
                i += 1 + name.len();
                push(&mut out, Tok::Var(c as char, name), line);
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                let name: String = b[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                    .map(|c| *c as char)
                    .collect();
                i += name.len();
                push(&mut out, Tok::Word(name), line);
            }
            _ => {
                let two = if i + 1 < b.len() { b[i + 1] } else { 0 };
                let (tok, n) = match (c, two) {
                    (b':', b'=') => (Tok::Assign, 2),
                    (b'<', b'=') => (Tok::Le, 2),
                    (b'>', b'=') => (Tok::Ge, 2),
                    (b'(', _) => (Tok::LParen, 1),
                    (b')', _) => (Tok::RParen, 1),
                    (b'[', _) => (Tok::LBrack, 1),
                    (b']', _) => (Tok::RBrack, 1),
                    (b',', _) => (Tok::Comma, 1),
                    (b'+', _) => (Tok::Plus, 1),
                    (b'-', _) => (Tok::Minus, 1),
                    (b'*', _) => (Tok::Star, 1),
                    (b'/', _) => (Tok::Slash, 1),
                    (b'&', _) => (Tok::Amp, 1),
                    (b'=', _) => (Tok::Eq, 1),
                    (b'#', _) => (Tok::Ne, 1),
                    (b'<', _) => (Tok::Lt, 1),
                    (b'>', _) => (Tok::Gt, 1),
                    _ => {
                        let ch = src[i..].chars().next().unwrap_or('?');
                        return Err(CompileError::new(
                            line,
                            format!("unexpected character `{ch}`"),
                        ));
                    }
                };
                push(&mut out, tok, line);
                i += n;
            }
        }
    }
    push(&mut out, Tok::Newline, line);
    push(&mut out, Tok::Eof, line);
    Ok(out)
}

/// A number at the start of `b`: decimal or `0…h` hex integers, reals with a point and an
/// optional exponent (ksp.md §1.1).
fn number(b: &[u8], line: u32) -> Result<(Tok, usize), CompileError> {
    let run = b
        .iter()
        .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
        .count();
    let word = std::str::from_utf8(&b[..run]).unwrap_or("");
    if word.bytes().all(|c| c.is_ascii_digit()) {
        // a real: digits, a point, digits, an exponent; but not `12.and.`
        if run < b.len() && b[run] == b'.' && !b[run..].starts_with(b"...") {
            let after: String = b[run + 1..]
                .iter()
                .take_while(|c| c.is_ascii_alphabetic())
                .map(|c| c.to_ascii_lowercase() as char)
                .collect();
            let op = matches!(after.as_str(), "and" | "or" | "xor" | "not")
                && b.get(run + 1 + after.len()) == Some(&b'.');
            if !op {
                let mut j = run + 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j < b.len() && (b[j] == b'e' || b[j] == b'E') {
                    let mut k = j + 1;
                    if k < b.len() && (b[k] == b'+' || b[k] == b'-') {
                        k += 1;
                    }
                    let digits = b[k..].iter().take_while(|c| c.is_ascii_digit()).count();
                    if digits == 0 {
                        return Err(CompileError::new(line, "a real's exponent needs digits"));
                    }
                    j = k + digits;
                }
                if j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == b'_') {
                    return Err(CompileError::new(line, "a malformed real number"));
                }
                let text = std::str::from_utf8(&b[..j]).unwrap_or("0");
                let v: f64 = text
                    .parse()
                    .or_else(|_| format!("{text}0").parse())
                    .map_err(|_| {
                        CompileError::new(line, format!("`{text}` is not a real number"))
                    })?;
                return Ok((Tok::Real(v), j));
            }
        }
        let v: i64 = word.parse().unwrap_or(i64::MAX);
        if v > 2_147_483_648 {
            return Err(CompileError::new(
                line,
                format!("{word} is outside the 32-bit integer range"),
            ));
        }
        return Ok((Tok::Int(v), run));
    }
    // hexadecimal: a leading digit, hex digits, a trailing h
    if let Some(hex) = word.strip_suffix(['h', 'H'])
        && !hex.is_empty()
        && hex.bytes().all(|c| c.is_ascii_hexdigit())
    {
        let digits = hex.trim_start_matches('0');
        if digits.len() > 8 {
            return Err(CompileError::new(
                line,
                format!("{word} is wider than 32 bits"),
            ));
        }
        let v = u32::from_str_radix(if digits.is_empty() { "0" } else { digits }, 16).unwrap_or(0);
        return Ok((Tok::Int(v as i32 as i64), run));
    }
    Err(CompileError::new(
        line,
        format!("`{word}` is not a number (reals need a decimal point)"),
    ))
}
