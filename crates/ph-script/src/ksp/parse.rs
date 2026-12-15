//! The KSP parser: tokens to a syntax tree (names not yet resolved).

use super::CompileError;
use super::lex::{Tok, Token};

/// Deepest nesting of expressions and blocks the parser accepts (a fuzzed script cannot
/// overflow the stack).
pub const MAX_DEPTH: usize = 200;
/// Most operators in one expression (the checker and the interpreter walk expression trees
/// recursively, so their size is capped; ksp.md Part 7).
pub const MAX_OPERATORS: usize = 400;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BinOp {
    Mul,
    Div,
    Mod,
    Add,
    Sub,
    BitAnd,
    BitXor,
    BitOr,
    Concat,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Xor,
    Or,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    BitNot,
    Not,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Int(i64, u32),
    Real(f64, u32),
    Str(String, u32),
    /// A variable, with its index when it is an array cell.
    Var {
        prefix: char,
        name: String,
        index: Option<Box<Expr>>,
        line: u32,
    },
    /// A bare word as an argument (PGS keys, preprocessor symbols).
    Bare(String, u32),
    Call {
        name: String,
        args: Vec<Expr>,
        line: u32,
    },
    Unary(UnOp, Box<Expr>, u32),
    Bin(BinOp, Box<Expr>, Box<Expr>, u32),
    /// A parenthesised list (array initializers only).
    List(Vec<Expr>, u32),
}

impl Expr {
    pub fn line(&self) -> u32 {
        match self {
            Expr::Int(_, l)
            | Expr::Real(_, l)
            | Expr::Str(_, l)
            | Expr::Bare(_, l)
            | Expr::Unary(_, _, l)
            | Expr::Bin(_, _, _, l)
            | Expr::List(_, l) => *l,
            Expr::Var { line, .. } | Expr::Call { line, .. } => *line,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DeclKind {
    Plain,
    Const,
    Polyphonic,
    /// `ui_<kind>` (without the `ui_`).
    Ui(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Stmt {
    Declare {
        kind: DeclKind,
        prefix: char,
        name: String,
        size: Option<Expr>,
        args: Vec<Expr>,
        init: Option<Expr>,
        line: u32,
    },
    Assign {
        target: Expr,
        value: Expr,
        line: u32,
    },
    If {
        cond: Expr,
        then: Vec<Stmt>,
        otherwise: Vec<Stmt>,
        line: u32,
    },
    Select {
        value: Expr,
        cases: Vec<Case>,
        line: u32,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
        line: u32,
    },
    Continue(u32),
    Exit(u32),
    CallFn(String, u32),
    /// A command used as a statement (its result, if any, is dropped).
    Command {
        name: String,
        args: Vec<Expr>,
        line: u32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub lo: Expr,
    pub hi: Option<Expr>,
    pub body: Vec<Stmt>,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallbackDef {
    pub name: String,
    /// The widget of `on ui_control ($w)`.
    pub widget: Option<(char, String)>,
    pub body: Vec<Stmt>,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FunctionDef {
    pub name: String,
    pub body: Vec<Stmt>,
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Callback(CallbackDef),
    Function(FunctionDef),
}

pub fn parse(tokens: &[Token]) -> Result<Vec<Item>, CompileError> {
    let mut p = Parser {
        t: tokens,
        i: 0,
        depth: 0,
        ops: 0,
    };
    p.program()
}

struct Parser<'a> {
    t: &'a [Token],
    i: usize,
    depth: usize,
    /// Operators in the expression being read.
    ops: usize,
}

fn is_kw(t: &Tok, kw: &str) -> bool {
    matches!(t, Tok::Word(w) if w.eq_ignore_ascii_case(kw))
}

impl Parser<'_> {
    fn peek(&self) -> &Tok {
        &self.t[self.i.min(self.t.len() - 1)].tok
    }

    fn line(&self) -> u32 {
        self.t[self.i.min(self.t.len() - 1)].line
    }

    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.i < self.t.len() - 1 {
            self.i += 1;
        }
        t
    }

    fn err<T>(&self, msg: impl Into<String>) -> Result<T, CompileError> {
        Err(CompileError::new(self.line(), msg))
    }

    fn describe(t: &Tok) -> String {
        match t {
            Tok::Var(p, n) => format!("{p}{n}"),
            Tok::Word(w) => w.clone(),
            Tok::Int(v) => v.to_string(),
            Tok::Real(v) => v.to_string(),
            Tok::Str(s) => format!("\"{s}\""),
            Tok::Newline => "the end of the line".into(),
            Tok::Eof => "the end of the script".into(),
            other => format!("{other:?}"),
        }
    }

    fn expect(&mut self, want: &Tok, what: &str) -> Result<(), CompileError> {
        if self.peek() == want {
            self.next();
            Ok(())
        } else {
            self.err(format!(
                "expected {what}, found {}",
                Self::describe(self.peek())
            ))
        }
    }

    fn expect_kw(&mut self, kw: &str) -> Result<(), CompileError> {
        if is_kw(self.peek(), kw) {
            self.next();
            Ok(())
        } else {
            self.err(format!(
                "expected `{kw}`, found {}",
                Self::describe(self.peek())
            ))
        }
    }

    fn skip_newlines(&mut self) {
        while *self.peek() == Tok::Newline {
            self.next();
        }
    }

    fn end_of_statement(&mut self) -> Result<(), CompileError> {
        match self.peek() {
            Tok::Newline => {
                self.next();
                Ok(())
            }
            Tok::Eof => Ok(()),
            other => self.err(format!(
                "expected the end of the line, found {} (one statement per line)",
                Self::describe(other)
            )),
        }
    }

    fn deeper(&mut self) -> Result<(), CompileError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err(format!("nested more than {MAX_DEPTH} deep"));
        }
        Ok(())
    }

    fn word(&mut self, what: &str) -> Result<String, CompileError> {
        match self.next() {
            Tok::Word(w) => Ok(w),
            other => {
                self.i -= 1;
                self.err(format!("expected {what}, found {}", Self::describe(&other)))
            }
        }
    }

    fn program(&mut self) -> Result<Vec<Item>, CompileError> {
        let mut items = Vec::new();
        loop {
            self.skip_newlines();
            let line = self.line();
            match self.peek().clone() {
                Tok::Eof => return Ok(items),
                t if is_kw(&t, "on") => {
                    self.next();
                    let name = self.word("a callback name")?.to_ascii_lowercase();
                    let mut widget = None;
                    if *self.peek() == Tok::LParen {
                        self.next();
                        match self.next() {
                            Tok::Var(p, n) => widget = Some((p, n)),
                            _ => return self.err("expected a widget variable"),
                        }
                        self.expect(&Tok::RParen, "`)`")?;
                    }
                    self.end_of_statement()?;
                    let body = self.block(&["end"])?;
                    self.expect_kw("end")?;
                    self.expect_kw("on")?;
                    self.end_of_statement()?;
                    items.push(Item::Callback(CallbackDef {
                        name,
                        widget,
                        body,
                        line,
                    }));
                }
                t if is_kw(&t, "function") => {
                    self.next();
                    let name = self.word("a function name")?;
                    if *self.peek() == Tok::LParen {
                        self.next();
                        self.expect(&Tok::RParen, "`)` (functions take no arguments)")?;
                    }
                    self.end_of_statement()?;
                    let body = self.block(&["end"])?;
                    self.expect_kw("end")?;
                    self.expect_kw("function")?;
                    self.end_of_statement()?;
                    items.push(Item::Function(FunctionDef { name, body, line }));
                }
                other => {
                    return self.err(format!(
                        "only callbacks (`on …`) and functions may stand at the top level, found {}",
                        Self::describe(&other)
                    ));
                }
            }
        }
    }

    /// Statements up to (not including) a line starting with one of `stops`.
    fn block(&mut self, stops: &[&str]) -> Result<Vec<Stmt>, CompileError> {
        self.deeper()?;
        let mut out = Vec::new();
        loop {
            self.skip_newlines();
            if *self.peek() == Tok::Eof {
                return self.err("the script ends inside a block (a missing `end …`)");
            }
            if stops.iter().any(|s| is_kw(self.peek(), s)) {
                break;
            }
            out.push(self.statement()?);
        }
        self.depth -= 1;
        Ok(out)
    }

    fn statement(&mut self) -> Result<Stmt, CompileError> {
        let line = self.line();
        let t = self.peek().clone();
        let s = match &t {
            Tok::Word(w) => match w.to_ascii_lowercase().as_str() {
                "declare" => {
                    self.next();
                    self.declare(line)?
                }
                "if" => {
                    self.next();
                    let cond = self.expr()?;
                    self.end_of_statement()?;
                    let then = self.block(&["else", "end"])?;
                    let mut otherwise = Vec::new();
                    if is_kw(self.peek(), "else") {
                        self.next();
                        self.end_of_statement()?;
                        otherwise = self.block(&["end"])?;
                    }
                    self.expect_kw("end")?;
                    self.expect_kw("if")?;
                    Stmt::If {
                        cond,
                        then,
                        otherwise,
                        line,
                    }
                }
                "select" => {
                    self.next();
                    let value = self.expr()?;
                    self.end_of_statement()?;
                    let mut cases = Vec::new();
                    loop {
                        self.skip_newlines();
                        if is_kw(self.peek(), "end") {
                            break;
                        }
                        let cl = self.line();
                        self.expect_kw("case")?;
                        let lo = self.expr()?;
                        let hi = if is_kw(self.peek(), "to") {
                            self.next();
                            Some(self.expr()?)
                        } else {
                            None
                        };
                        self.end_of_statement()?;
                        let body = self.block(&["case", "end"])?;
                        cases.push(Case {
                            lo,
                            hi,
                            body,
                            line: cl,
                        });
                    }
                    self.expect_kw("end")?;
                    self.expect_kw("select")?;
                    Stmt::Select { value, cases, line }
                }
                "while" => {
                    self.next();
                    let cond = self.expr()?;
                    self.end_of_statement()?;
                    let body = self.block(&["end"])?;
                    self.expect_kw("end")?;
                    self.expect_kw("while")?;
                    Stmt::While { cond, body, line }
                }
                "continue" => {
                    self.next();
                    Stmt::Continue(line)
                }
                "exit" => {
                    self.next();
                    Stmt::Exit(line)
                }
                "call" => {
                    self.next();
                    let name = self.word("a function name")?;
                    if *self.peek() == Tok::LParen {
                        self.next();
                        self.expect(&Tok::RParen, "`)` (functions take no arguments)")?;
                    }
                    Stmt::CallFn(name, line)
                }
                _ => {
                    let name = self.word("a statement")?;
                    let args = if *self.peek() == Tok::LParen {
                        self.args()?
                    } else {
                        Vec::new()
                    };
                    Stmt::Command { name, args, line }
                }
            },
            Tok::Var(..) => {
                let target = self.primary()?;
                if !matches!(target, Expr::Var { .. }) {
                    return self.err("expected a variable to assign to");
                }
                self.expect(&Tok::Assign, "`:=`")?;
                let value = self.expr()?;
                Stmt::Assign {
                    target,
                    value,
                    line,
                }
            }
            other => {
                return self.err(format!(
                    "expected a statement, found {}",
                    Self::describe(other)
                ));
            }
        };
        self.end_of_statement()?;
        Ok(s)
    }

    fn declare(&mut self, line: u32) -> Result<Stmt, CompileError> {
        let mut kind = DeclKind::Plain;
        if is_kw(self.peek(), "const") {
            self.next();
            kind = DeclKind::Const;
        } else if is_kw(self.peek(), "polyphonic") {
            self.next();
            kind = DeclKind::Polyphonic;
        }
        if let Tok::Word(w) = self.peek().clone() {
            match w.to_ascii_lowercase().strip_prefix("ui_") {
                Some(k) if kind == DeclKind::Plain => {
                    self.next();
                    kind = DeclKind::Ui(k.to_string());
                }
                _ => return self.err(format!("`{w}` is not a declaration keyword")),
            }
        }
        let (prefix, name) = match self.next() {
            Tok::Var(p, n) => (p, n),
            other => {
                return self.err(format!(
                    "expected a variable name, found {}",
                    Self::describe(&other)
                ));
            }
        };
        let size = if *self.peek() == Tok::LBrack {
            self.next();
            let e = self.expr()?;
            self.expect(&Tok::RBrack, "`]`")?;
            Some(e)
        } else {
            None
        };
        let args = if *self.peek() == Tok::LParen && matches!(kind, DeclKind::Ui(_)) {
            self.args()?
        } else {
            Vec::new()
        };
        let init = if *self.peek() == Tok::Assign {
            self.next();
            if size.is_some() && *self.peek() == Tok::LParen {
                let l = self.line();
                Some(Expr::List(self.args()?, l))
            } else {
                Some(self.expr()?)
            }
        } else {
            None
        };
        Ok(Stmt::Declare {
            kind,
            prefix,
            name,
            size,
            args,
            init,
            line,
        })
    }

    fn args(&mut self) -> Result<Vec<Expr>, CompileError> {
        self.expect(&Tok::LParen, "`(`")?;
        let mut out = Vec::new();
        if *self.peek() == Tok::RParen {
            self.next();
            return Ok(out);
        }
        loop {
            out.push(self.expr()?);
            match self.next() {
                Tok::Comma => {}
                Tok::RParen => return Ok(out),
                other => {
                    self.i -= 1;
                    return self.err(format!(
                        "expected `,` or `)`, found {}",
                        Self::describe(&other)
                    ));
                }
            }
        }
    }

    pub fn expr(&mut self) -> Result<Expr, CompileError> {
        if self.depth == 0 {
            self.ops = 0;
        }
        self.deeper()?;
        let e = self.binary(0);
        self.depth -= 1;
        e
    }

    /// Counts one operator of the expression being read.
    fn operator(&mut self) -> Result<(), CompileError> {
        self.ops += 1;
        if self.ops > MAX_OPERATORS {
            return self.err(format!(
                "this expression has more than {MAX_OPERATORS} operators; split it over several lines"
            ));
        }
        Ok(())
    }

    /// Precedence levels, loosest first (ksp.md §1.3, Beast decision).
    fn level_op(level: usize, t: &Tok) -> Option<BinOp> {
        Some(match (level, t) {
            (0, t) if is_kw(t, "or") => BinOp::Or,
            (1, t) if is_kw(t, "xor") => BinOp::Xor,
            (2, t) if is_kw(t, "and") => BinOp::And,
            (4, Tok::Eq) => BinOp::Eq,
            (4, Tok::Ne) => BinOp::Ne,
            (4, Tok::Lt) => BinOp::Lt,
            (4, Tok::Gt) => BinOp::Gt,
            (4, Tok::Le) => BinOp::Le,
            (4, Tok::Ge) => BinOp::Ge,
            (5, Tok::Amp) => BinOp::Concat,
            (6, Tok::BitOr) => BinOp::BitOr,
            (7, Tok::BitXor) => BinOp::BitXor,
            (8, Tok::BitAnd) => BinOp::BitAnd,
            (9, Tok::Plus) => BinOp::Add,
            (9, Tok::Minus) => BinOp::Sub,
            (10, Tok::Star) => BinOp::Mul,
            (10, Tok::Slash) => BinOp::Div,
            (10, t) if is_kw(t, "mod") => BinOp::Mod,
            _ => return None,
        })
    }

    fn binary(&mut self, level: usize) -> Result<Expr, CompileError> {
        if level == 3 {
            // `not`, between `and` and the comparisons
            if is_kw(self.peek(), "not") {
                let line = self.line();
                self.next();
                self.operator()?;
                self.deeper()?;
                let e = self.binary(3)?;
                self.depth -= 1;
                return Ok(Expr::Unary(UnOp::Not, Box::new(e), line));
            }
            return self.binary(4);
        }
        if level == 11 {
            return self.unary();
        }
        let mut left = self.binary(level + 1)?;
        while let Some(op) = Self::level_op(level, self.peek()) {
            let line = self.line();
            self.next();
            self.operator()?;
            let right = self.binary(level + 1)?;
            left = Expr::Bin(op, Box::new(left), Box::new(right), line);
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, CompileError> {
        let line = self.line();
        match self.peek() {
            Tok::Minus => {
                self.next();
                // the one literal that exists only negated
                if *self.peek() == Tok::Int(2_147_483_648) {
                    self.next();
                    return Ok(Expr::Int(-2_147_483_648, line));
                }
                self.operator()?;
                self.deeper()?;
                let e = self.unary()?;
                self.depth -= 1;
                Ok(match e {
                    // -(-2147483648) wraps at run time, like every 32-bit overflow
                    Expr::Int(v, l) if -v <= i32::MAX as i64 => Expr::Int(-v, l),
                    Expr::Real(v, l) => Expr::Real(-v, l),
                    e => Expr::Unary(UnOp::Neg, Box::new(e), line),
                })
            }
            Tok::BitNot => {
                self.next();
                self.operator()?;
                self.deeper()?;
                let e = self.unary()?;
                self.depth -= 1;
                Ok(Expr::Unary(UnOp::BitNot, Box::new(e), line))
            }
            _ => {
                let e = self.primary()?;
                if let Expr::Int(v, l) = e
                    && v == 2_147_483_648
                {
                    return Err(CompileError::new(
                        l,
                        "2147483648 is outside the 32-bit integer range",
                    ));
                }
                Ok(e)
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, CompileError> {
        let line = self.line();
        match self.next() {
            Tok::Int(v) => Ok(Expr::Int(v, line)),
            Tok::Real(v) => Ok(Expr::Real(v, line)),
            Tok::Str(s) => Ok(Expr::Str(s, line)),
            Tok::LParen => {
                let e = self.expr()?;
                self.expect(&Tok::RParen, "`)`")?;
                Ok(e)
            }
            Tok::Var(prefix, name) => {
                let index = if *self.peek() == Tok::LBrack {
                    self.next();
                    let e = self.expr()?;
                    self.expect(&Tok::RBrack, "`]`")?;
                    Some(Box::new(e))
                } else {
                    None
                };
                Ok(Expr::Var {
                    prefix,
                    name,
                    index,
                    line,
                })
            }
            Tok::Word(w) => {
                if *self.peek() == Tok::LParen {
                    let args = self.args()?;
                    Ok(Expr::Call {
                        name: w,
                        args,
                        line,
                    })
                } else {
                    Ok(Expr::Bare(w, line))
                }
            }
            other => {
                self.i -= 1;
                self.err(format!(
                    "expected a value, found {}",
                    Self::describe(&other)
                ))
            }
        }
    }
}
