//! Syntax highlighting for the script editor (M3b/T6, owner decision 4): Luau and KSP.
//!
//! Pure: [`tokens`] cuts a whole script into [`Span`]s (the whole text, not line by line, so a
//! comment or string that spans lines stays one token), and [`layout`] turns them into an egui
//! `LayoutJob` coloured by the theme ([`crate::theme::Theme::syntax`]), with the lines that
//! have an error underlined.
//!
//! - **Luau:** keywords, strings (`"…"`, `'…'`, `` `…` `` and long `[[…]]` / `[=[…]=]`),
//!   numbers (decimal, `0x`, `0b`, `_` separators, exponents), comments (`--` and long
//!   `--[[…]]`), and the host API names of `docs/formats/luau-api.md` (callbacks and
//!   functions; not after a `.` or `:`, so `e.key` stays plain).
//! - **KSP** (from `docs/formats/ksp.md` only): case-insensitive keywords (`on … end on`,
//!   `if`, `select`, `while`, `function`, `declare`, `const`, `polyphonic`, `ui_*` widget
//!   kinds, the word operators and `.and.`-style bit operators), variables with their type
//!   prefix (`$ % ~ @ ! ?`), integer, hex (`0ff0000h`) and real (`2.`, `1.25e5`) literals,
//!   strings, `{ … }` comments (they may span lines and do not nest), callback names after
//!   `on`, and the subset's built-ins.

use crate::theme::Theme;
use egui::text::{LayoutJob, TextFormat};
use egui::{FontId, Stroke};
use ph_core::ScriptLanguage;
use std::collections::BTreeSet;
use std::ops::Range;

/// What a piece of script text is.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Plain,
    Keyword,
    /// A host API name: a Luau host function or callback, a KSP built-in or callback name.
    Api,
    /// A KSP variable (`$x`, `%a`, `~r`, `@s`, `!s`, `?r`).
    Variable,
    String,
    Number,
    Comment,
}

impl Token {
    pub const ALL: [Token; 7] = [
        Token::Plain,
        Token::Keyword,
        Token::Api,
        Token::Variable,
        Token::String,
        Token::Number,
        Token::Comment,
    ];
}

/// One token: a byte range of the script and its kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub token: Token,
}

/// Luau's reserved words (and the contextual `continue`, `export`, `type`).
pub const LUAU_KEYWORDS: &[&str] = &[
    "and", "break", "continue", "do", "else", "elseif", "end", "export", "false", "for",
    "function", "if", "in", "local", "nil", "not", "or", "repeat", "return", "then", "true",
    "type", "until", "while",
];

/// The host API a Luau script sees (`docs/formats/luau-api.md` §2–§3): its callbacks and the
/// host's functions. Every function here is one of the sandbox's pinned globals
/// (`ph_script::luau::GLOBALS`; a test keeps the two in step).
pub const LUAU_CALLBACKS: &[&str] = &[
    "on_init",
    "on_note",
    "on_release",
    "on_controller",
    "on_control",
    "on_timer",
];
pub const LUAU_HOST_FUNCTIONS: &[&str] = &[
    "play_note",
    "release_note",
    "ignore_event",
    "event_id",
    "change_tune",
    "change_volume",
    "change_pan",
    "set_group_param",
    "set_zone_param",
    "set_control",
    "now",
    "sample_rate",
    "ms",
    "wait",
    "set_timer",
    "log",
];

/// KSP keywords (ksp.md §1.2–§1.6, §2.1, Part 4): matched case-insensitively.
pub const KSP_KEYWORDS: &[&str] = &[
    "on",
    "end",
    "if",
    "else",
    "select",
    "case",
    "to",
    "while",
    "continue",
    "function",
    "call",
    "exit",
    "declare",
    "const",
    "polyphonic",
    "and",
    "or",
    "xor",
    "not",
    "mod",
    "ui_knob",
    "ui_slider",
    "ui_menu",
    "ui_button",
    "ui_switch",
    "ui_label",
    "ui_value_edit",
    "ui_table",
    "ui_xy",
    "ui_waveform",
    "ui_level_meter",
    "ui_file_selector",
    "ui_text_edit",
];

/// KSP callback names, as written after `on` (ksp.md §2.1).
pub const KSP_CALLBACKS: &[&str] = &[
    "init",
    "note",
    "release",
    "controller",
    "ui_control",
    "ui_controls",
    "ui_update",
    "persistence_changed",
    "poly_at",
    "rpn",
    "nrpn",
    "listener",
    "note_controller",
    "async_complete",
    "pgs_changed",
];

/// KSP built-ins the M3b subset names (ksp.md §1.4, §1.7, Part 3–5), case-insensitive.
pub const KSP_BUILTINS: &[&str] = &[
    "abs",
    "signbit",
    "sgn",
    "inc",
    "dec",
    "sh_left",
    "sh_right",
    "random",
    "msb",
    "lsb",
    "exp",
    "exp2",
    "log",
    "log2",
    "log10",
    "pow",
    "sqrt",
    "cbrt",
    "ceil",
    "floor",
    "round",
    "cos",
    "sin",
    "tan",
    "acos",
    "asin",
    "atan",
    "real",
    "int",
    "in_range",
    "wait",
    "wait_ticks",
    "play_note",
    "ignore_event",
    "note_off",
    "change_tune",
    "change_vol",
    "change_pan",
    "change_velo",
    "change_note",
    "set_event_par",
    "get_event_par",
    "by_marks",
    "set_event_mark",
    "delete_event_mark",
    "allow_group",
    "disallow_group",
    "get_group_idx",
    "find_group",
    "add_menu_item",
    "get_ui_id",
    "get_mod_idx",
    "make_persistent",
    "set_control_par",
    "set_engine_par",
    "message",
];

/// The script's tokens, in order, covering every byte of `text` (gaps are [`Token::Plain`]).
pub fn tokens(language: ScriptLanguage, text: &str) -> Vec<Span> {
    let raw = match language {
        ScriptLanguage::Luau => luau(text),
        ScriptLanguage::Ksp => ksp(text),
    };
    fill(raw, text.len())
}

/// Merges `raw` (non-plain, in order, not overlapping) into a cover of `0..len`.
fn fill(raw: Vec<Span>, len: usize) -> Vec<Span> {
    let mut out = Vec::with_capacity(raw.len() * 2 + 1);
    let mut at = 0;
    for s in raw {
        if s.range.start > at {
            out.push(Span {
                range: at..s.range.start,
                token: Token::Plain,
            });
        }
        at = s.range.end;
        out.push(s);
    }
    if at < len {
        out.push(Span {
            range: at..len,
            token: Token::Plain,
        });
    }
    out
}

fn ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_'
}

fn ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The end of a line from `i` (the index of the `\n`, or the end).
fn line_end(b: &[u8], i: usize) -> usize {
    b[i..]
        .iter()
        .position(|&c| c == b'\n')
        .map_or(b.len(), |p| i + p)
}

/// A Luau long bracket at `i` (`[[`, `[=[`, …): its level and where its body starts.
fn long_open(b: &[u8], i: usize) -> Option<(usize, usize)> {
    if b.get(i) != Some(&b'[') {
        return None;
    }
    let mut j = i + 1;
    while b.get(j) == Some(&b'=') {
        j += 1;
    }
    (b.get(j) == Some(&b'[')).then_some((j - i - 1, j + 1))
}

/// The end (exclusive) of a long bracket body of `level` starting at `from`.
fn long_close(b: &[u8], from: usize, level: usize) -> usize {
    let mut j = from;
    while j < b.len() {
        if b[j] == b']' {
            let mut k = j + 1;
            while k < b.len() && b[k] == b'=' && k - j - 1 < level {
                k += 1;
            }
            if k - j - 1 == level && b.get(k) == Some(&b']') {
                return k + 1;
            }
        }
        j += 1;
    }
    b.len()
}

/// A quoted string from `i` (the quote): ends at the matching quote, a newline (unclosed),
/// or the end; backslash escapes the next byte. Backtick strings may span lines.
fn quoted(b: &[u8], i: usize, escapes: bool) -> usize {
    let q = b[i];
    let mut j = i + 1;
    while j < b.len() {
        let c = b[j];
        if escapes && c == b'\\' {
            j += 2;
            continue;
        }
        if c == q {
            return j + 1;
        }
        if c == b'\n' && q != b'`' {
            return j;
        }
        j += 1;
    }
    b.len()
}

fn luau(text: &str) -> Vec<Span> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut push = |range: Range<usize>, token| out.push(Span { range, token });
    while i < b.len() {
        let c = b[i];
        if c == b'-' && b.get(i + 1) == Some(&b'-') {
            let end = match long_open(b, i + 2) {
                Some((level, body)) => long_close(b, body, level),
                None => line_end(b, i),
            };
            push(i..end, Token::Comment);
            i = end;
        } else if c == b'"' || c == b'\'' || c == b'`' {
            let end = quoted(b, i, true).min(b.len());
            push(i..end, Token::String);
            i = end;
        } else if let Some((level, body)) = long_open(b, i) {
            let end = long_close(b, body, level);
            push(i..end, Token::String);
            i = end;
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let mut j = i + 1;
            if c == b'0' && matches!(b.get(i + 1), Some(b'x' | b'X' | b'b' | b'B')) {
                j = i + 2;
                while j < b.len() && (b[j].is_ascii_hexdigit() || b[j] == b'_') {
                    j += 1;
                }
            } else {
                while j < b.len() {
                    let d = b[j];
                    let exp_sign = matches!(d, b'+' | b'-') && matches!(b[j - 1], b'e' | b'E');
                    if d.is_ascii_digit() || d == b'_' || d == b'.' || matches!(d, b'e' | b'E') {
                        j += 1;
                    } else if exp_sign {
                        j += 1;
                    } else {
                        break;
                    }
                }
            }
            push(i..j, Token::Number);
            i = j;
        } else if ident_start(c) {
            let mut j = i + 1;
            while j < b.len() && ident_char(b[j]) {
                j += 1;
            }
            let word = &text[i..j];
            // a field or method name (`e.key`, `x:log`) is not the global of the same name
            let field = i > 0 && matches!(b[i - 1], b'.' | b':') && !(i > 1 && b[i - 2] == b'.');
            if LUAU_KEYWORDS.contains(&word) {
                push(i..j, Token::Keyword);
            } else if !field
                && (LUAU_HOST_FUNCTIONS.contains(&word) || LUAU_CALLBACKS.contains(&word))
            {
                push(i..j, Token::Api);
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

fn ksp_number_end(b: &[u8], i: usize) -> usize {
    // hex: a leading 0, hex digits, a trailing h/H
    if b[i] == b'0' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_hexdigit() {
            j += 1;
        }
        if matches!(b.get(j), Some(b'h' | b'H')) && !b.get(j + 1).is_some_and(|&c| ident_char(c)) {
            return j + 1;
        }
    }
    let mut j = i;
    while j < b.len() && b[j].is_ascii_digit() {
        j += 1;
    }
    if b.get(j) == Some(&b'.') && !b.get(j + 1).is_some_and(|&c| c.is_ascii_alphabetic()) {
        // a real: `2.`, `2.5`, `1.25e5` (not the start of `.and.`)
        j += 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
    }
    if matches!(b.get(j), Some(b'e' | b'E')) {
        let mut k = j + 1;
        if matches!(b.get(k), Some(b'+' | b'-')) {
            k += 1;
        }
        if b.get(k).is_some_and(u8::is_ascii_digit) {
            while k < b.len() && b[k].is_ascii_digit() {
                k += 1;
            }
            j = k;
        }
    }
    j
}

fn ksp(text: &str) -> Vec<Span> {
    let b = text.as_bytes();
    let mut out: Vec<Span> = Vec::new();
    let mut i = 0;
    // the last word, lowercased: a callback name follows `on` (and `end on` is all keywords)
    let mut last_word = String::new();
    while i < b.len() {
        let c = b[i];
        if c == b'{' {
            let end = b[i..]
                .iter()
                .position(|&x| x == b'}')
                .map_or(b.len(), |p| i + p + 1);
            out.push(Span {
                range: i..end,
                token: Token::Comment,
            });
            i = end;
        } else if c == b'"' {
            let end = quoted(b, i, false);
            out.push(Span {
                range: i..end,
                token: Token::String,
            });
            i = end;
        } else if matches!(c, b'$' | b'%' | b'~' | b'@' | b'!' | b'?')
            && b.get(i + 1).is_some_and(|&x| ident_char(x))
        {
            let mut j = i + 1;
            while j < b.len() && ident_char(b[j]) {
                j += 1;
            }
            out.push(Span {
                range: i..j,
                token: Token::Variable,
            });
            last_word.clear();
            i = j;
        } else if c == b'.' {
            // `.and.` `.or.` `.xor.` `.not.`
            let word = ["and", "or", "xor", "not"].into_iter().find(|w| {
                let n = w.len();
                b.len() >= i + n + 2
                    && text[i + 1..i + 1 + n].eq_ignore_ascii_case(w)
                    && b[i + 1 + n] == b'.'
            });
            match word {
                Some(w) => {
                    let end = i + w.len() + 2;
                    out.push(Span {
                        range: i..end,
                        token: Token::Keyword,
                    });
                    i = end;
                }
                None => i += 1,
            }
        } else if c.is_ascii_digit() {
            let end = ksp_number_end(b, i);
            out.push(Span {
                range: i..end,
                token: Token::Number,
            });
            i = end;
        } else if ident_start(c) {
            let mut j = i + 1;
            while j < b.len() && ident_char(b[j]) {
                j += 1;
            }
            let word = text[i..j].to_ascii_lowercase();
            let is = |list: &[&str]| list.contains(&word.as_str());
            let token = if last_word == "on" && is(KSP_CALLBACKS) {
                Token::Api
            } else if is(KSP_KEYWORDS) {
                Token::Keyword
            } else if is(KSP_BUILTINS) {
                Token::Api
            } else {
                Token::Plain
            };
            if token != Token::Plain {
                out.push(Span { range: i..j, token });
            }
            last_word = word;
            i = j;
        } else {
            if !c.is_ascii_whitespace() {
                last_word.clear();
            }
            i += 1;
        }
    }
    out
}

/// The text as an egui layout: coloured by token through the theme, monospace, every line in
/// `error_lines` (1-based) underlined in the theme's error colour. No wrapping: one row per
/// line, so the editor's gutter lines up.
pub fn layout(
    language: ScriptLanguage,
    text: &str,
    theme: &Theme,
    font: FontId,
    error_lines: &BTreeSet<u32>,
) -> LayoutJob {
    let mut job = LayoutJob {
        text: text.to_string(),
        ..Default::default()
    };
    job.wrap.max_width = f32::INFINITY;
    let underline = Stroke::new(1.5, theme.colors.error);
    let mut line = 1u32;
    for s in tokens(language, text) {
        let colour = theme.syntax(s.token);
        // cut the token at line ends so only the error lines are underlined
        let mut from = s.range.start;
        while from < s.range.end {
            let nl = text[from..s.range.end].find('\n').map(|p| from + p);
            let to = nl.map_or(s.range.end, |p| p + 1);
            let mut f = TextFormat::simple(font.clone(), colour);
            if error_lines.contains(&line) {
                f.underline = underline;
            }
            job.sections.push(egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: egui::text::ByteIndex(from)..egui::text::ByteIndex(to),
                format: f,
            });
            if nl.is_some() {
                line += 1;
            }
            from = to;
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (text, token) for every non-plain token.
    fn marked(language: ScriptLanguage, text: &str) -> Vec<(&str, Token)> {
        tokens(language, text)
            .into_iter()
            .filter(|s| s.token != Token::Plain)
            .map(|s| (&text[s.range], s.token))
            .collect()
    }

    /// The host functions highlighted are exactly the sandbox's host globals: every one is in
    /// `ph_script::luau::GLOBALS`, and every global there that is not Luau's own library is
    /// highlighted (read from the source, so ph-ui needs no dependency on ph-script).
    #[test]
    fn the_luau_host_names_follow_the_pinned_globals() {
        let src = include_str!("../../ph-script/src/luau.rs");
        let needle = "pub const GLOBALS: &str = \"";
        let at = src.find(needle).unwrap() + needle.len();
        let globals: Vec<&str> = src[at..at + src[at..].find('"').unwrap()]
            .split(' ')
            .collect();
        for f in LUAU_HOST_FUNCTIONS {
            assert!(globals.contains(f), "{f} is not a script global");
        }
        const LUAU_LIBRARY: &[&str] = &[
            "_G",
            "_VERSION",
            "assert",
            "bit32",
            "buffer",
            "coroutine",
            "debug",
            "error",
            "getmetatable",
            "ipairs",
            "math",
            "newproxy",
            "next",
            "pairs",
            "pcall",
            "rawequal",
            "rawget",
            "rawlen",
            "rawset",
            "select",
            "setmetatable",
            "string",
            "table",
            "tonumber",
            "tostring",
            "type",
            "typeof",
            "unpack",
            "utf8",
            "vector",
            "xpcall",
        ];
        for g in &globals {
            assert!(
                LUAU_LIBRARY.contains(g) || LUAU_HOST_FUNCTIONS.contains(g),
                "the host global {g} is not highlighted"
            );
        }
    }

    #[test]
    fn tokens_cover_the_text_in_order() {
        for (lang, text) in [
            (ScriptLanguage::Luau, "local x = 1 -- c\nlog(\"hi\")"),
            (
                ScriptLanguage::Ksp,
                "on init\n  declare $x := 0ffh { c }\nend on",
            ),
            (ScriptLanguage::Luau, ""),
            (ScriptLanguage::Ksp, "{ unclosed"),
        ] {
            let t = tokens(lang, text);
            let mut at = 0;
            for s in &t {
                assert_eq!(s.range.start, at, "{text:?}: {t:?}");
                at = s.range.end;
            }
            assert_eq!(at, text.len());
        }
    }

    #[test]
    fn luau_tokens() {
        use Token::*;
        let src = "local n = 0x1F + 1_000 + 2.5e-3 -- count\n\
                   function on_note(e)\n  play_note(e.key + 12, 'a\\'b', `t{1}`)\n\
                   --[[ long\ncomment ]] log([==[ raw ]] ]==], e.log)\nend";
        assert_eq!(
            marked(ScriptLanguage::Luau, src),
            vec![
                ("local", Keyword),
                ("0x1F", Number),
                ("1_000", Number),
                ("2.5e-3", Number),
                ("-- count", Comment),
                ("function", Keyword),
                ("on_note", Api),
                ("play_note", Api),
                ("12", Number),
                ("'a\\'b'", String),
                ("`t{1}`", String),
                ("--[[ long\ncomment ]]", Comment),
                ("log", Api),
                ("[==[ raw ]] ]==]", String),
                ("end", Keyword),
            ]
        );
    }

    #[test]
    fn an_unclosed_luau_string_stops_at_its_line() {
        let src = "x = \"open\ny = 1";
        let m = marked(ScriptLanguage::Luau, src);
        assert_eq!(m[0], ("\"open", Token::String));
        assert_eq!(m[1], ("1", Token::Number));
    }

    #[test]
    fn ksp_tokens() {
        use Token::*;
        let src = "On Init\n  declare const $MAX := 0ff0000h\n  declare ui_knob $Gain (0, 100, 1)\n\
                   declare ~r := 2. { a\nlong comment }\nend on\n\
                   on note\n  if ($EVENT_NOTE mod 12 = 0 .and. %keys[1] # 1.25e5)\n\
                   play_note(60, 100, 0, -1) message(\"x\" & @s & !names[0] & ?reals[0])\n  end if\nend on";
        assert_eq!(
            marked(ScriptLanguage::Ksp, src),
            vec![
                ("On", Keyword),
                ("Init", Api),
                ("declare", Keyword),
                ("const", Keyword),
                ("$MAX", Variable),
                ("0ff0000h", Number),
                ("declare", Keyword),
                ("ui_knob", Keyword),
                ("$Gain", Variable),
                ("0", Number),
                ("100", Number),
                ("1", Number),
                ("declare", Keyword),
                ("~r", Variable),
                ("2.", Number),
                ("{ a\nlong comment }", Comment),
                ("end", Keyword),
                ("on", Keyword),
                ("on", Keyword),
                ("note", Api),
                ("if", Keyword),
                ("$EVENT_NOTE", Variable),
                ("mod", Keyword),
                ("12", Number),
                ("0", Number),
                (".and.", Keyword),
                ("%keys", Variable),
                ("1", Number),
                ("1.25e5", Number),
                ("play_note", Api),
                ("60", Number),
                ("100", Number),
                ("0", Number),
                ("1", Number),
                ("message", Api),
                ("\"x\"", String),
                ("@s", Variable),
                ("!names", Variable),
                ("0", Number),
                ("?reals", Variable),
                ("0", Number),
                ("end", Keyword),
                ("if", Keyword),
                ("end", Keyword),
                ("on", Keyword),
            ]
        );
    }

    #[test]
    fn layout_underlines_only_the_error_lines() {
        let theme = Theme::default_theme();
        let font = FontId::monospace(12.0);
        let text = "local a = 1\nlocal b = = 2\nlog(a)\n";
        let job = layout(
            ScriptLanguage::Luau,
            text,
            &theme,
            font,
            &BTreeSet::from([2]),
        );
        assert_eq!(job.text, text);
        let mut covered = 0;
        let range = |s: &egui::text::LayoutSection| s.byte_range.start.0..s.byte_range.end.0;
        for s in &job.sections {
            let r = range(s);
            assert_eq!(r.start, covered);
            covered = r.end;
            let line = 1 + text[..r.start].matches('\n').count();
            let underlined = s.format.underline != Stroke::NONE;
            assert_eq!(underlined, line == 2, "{:?}", &text[r]);
        }
        assert_eq!(covered, text.len());
        let kw = job
            .sections
            .iter()
            .find(|s| &text[range(s)] == "local")
            .unwrap();
        assert_eq!(kw.format.color, theme.syntax(Token::Keyword));
    }
}
