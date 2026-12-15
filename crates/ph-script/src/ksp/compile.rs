//! The checker and code generator: a syntax tree to a [`Program`] of flat instruction lists
//! (one per callback and function). Expressions stay small typed trees, evaluated whole;
//! control flow is jumps, so a callback can stop at a `wait()` anywhere (inside `while`,
//! `if` or a called function) and resume later from its saved position.

use super::names::{self, A, Allowed, BArr, BVar, Fn, Ret};
use super::parse::{self, BinOp, CallbackDef, DeclKind, Expr, Item, Stmt, UnOp};
use super::{CompileError, Ty};
use std::collections::HashMap;

/// A compiled expression.
#[derive(Clone, Debug)]
pub enum E {
    I(i32),
    R(f64),
    S(String),
    Int(usize),
    Real(usize),
    Str(usize),
    Poly(usize, u32),
    IElem(usize, Box<E>, u32),
    RElem(usize, Box<E>, u32),
    SElem(usize, Box<E>, u32),
    BVar(BVar, u32),
    BElem(BArr, Box<E>, u32),
    Un(Un, Box<E>, u32),
    Bin(Bin, Box<E>, Box<E>, u32),
    Call(Fn, Vec<Arg>, u32),
    /// An unsupported command or built-in variable: logged when reached, its value the
    /// type's zero.
    Unsupported(usize, Ty, u32),
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Un {
    INeg,
    RNeg,
    BitNot,
    Not,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Bin {
    I(BinOp),
    R(BinOp),
    /// A comparison of two strings.
    S(BinOp),
    And,
    Or,
    Xor,
    Concat,
}

#[derive(Clone, Debug)]
pub enum Arg {
    E(E),
    /// A variable itself (declaration index).
    Var(usize),
    /// An integer variable or cell to change.
    L(LV),
}

/// Something assigned to.
#[derive(Clone, Debug)]
pub enum LV {
    Int(usize),
    Real(usize),
    Str(usize),
    Poly(usize),
    IElem(usize, E),
    RElem(usize, E),
    SElem(usize, E),
}

#[derive(Clone, Debug)]
pub enum Op {
    Assign(LV, E),
    Exec(Fn, Vec<Arg>),
    /// An unsupported statement-level command (index into [`Program::unsupported`]).
    Unsupported(usize),
    /// A declaration's `:=` part, or its array initializer (declaration index).
    Init(usize, Vec<E>),
    Jump(usize),
    JumpIfNot(E, usize),
    /// `select`: (lo, hi, target) in order, then the end.
    Select(E, Vec<(i32, i32, usize)>, usize),
    Call(usize),
    Exit,
    Wait(E),
}

#[derive(Clone, Debug)]
pub struct Line {
    pub op: Op,
    pub line: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Cb {
    Init,
    Note,
    Release,
    Controller,
    UiControl,
    UiControls,
    PersistenceChanged,
}

impl Cb {
    pub fn name(self) -> &'static str {
        match self {
            Cb::Init => "init",
            Cb::Note => "note",
            Cb::Release => "release",
            Cb::Controller => "controller",
            Cb::UiControl => "ui_control",
            Cb::UiControls => "ui_controls",
            Cb::PersistenceChanged => "persistence_changed",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum WidgetKind {
    Knob,
    Slider,
    Menu,
    Button,
    Switch,
    Label,
}

impl WidgetKind {
    pub fn name(self) -> &'static str {
        match self {
            WidgetKind::Knob => "knob",
            WidgetKind::Slider => "slider",
            WidgetKind::Menu => "menu",
            WidgetKind::Button => "button",
            WidgetKind::Switch => "switch",
            WidgetKind::Label => "label",
        }
    }
}

#[derive(Clone, Debug)]
pub enum VarKind {
    Plain,
    Const,
    Poly(usize),
    Widget(usize),
}

/// One declared variable.
#[derive(Clone, Debug)]
pub struct Decl {
    /// The name as declared, without its prefix.
    pub name: String,
    pub prefix: char,
    pub ty: Ty,
    /// Cells, for arrays.
    pub len: Option<usize>,
    /// Index into the store of its type (scalars and arrays separately).
    pub slot: usize,
    pub kind: VarKind,
    pub line: u32,
    /// Constant value (consts only).
    pub value: Option<super::vm::V>,
}

#[derive(Clone, Debug)]
pub struct WidgetDecl {
    pub kind: WidgetKind,
    pub decl: usize,
    /// The declaration's parameters: knob (min, max, ratio), slider (min, max), label (w, h).
    pub params: Vec<i32>,
}

/// A compiled script.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub codes: Vec<Vec<Line>>,
    pub callbacks: HashMap<Cb, usize>,
    /// `on ui_control ($w)` by widget index.
    pub ui_callbacks: HashMap<usize, usize>,
    pub decls: Vec<Decl>,
    pub widgets: Vec<WidgetDecl>,
    pub n_int: usize,
    pub n_real: usize,
    pub n_str: usize,
    pub iarr: Vec<usize>,
    pub rarr: Vec<usize>,
    pub sarr: Vec<usize>,
    pub n_poly: usize,
    /// Unsupported names reached at run time (name, line).
    pub unsupported: Vec<(String, u32)>,
    /// Unsupported reserved-prefix constants, by `UNSUPPORTED_BASE + index`.
    pub unsupported_consts: Vec<String>,
    /// The load report: every unsupported name with its line, in line order.
    pub report: Vec<(String, u32)>,
    /// Warnings found while compiling (line, text).
    pub warnings: Vec<(u32, String)>,
    /// Preprocessor directives met (approximated), with their first line.
    pub directives: Vec<(String, u32)>,
}

pub fn compile(src: &str) -> Result<Program, CompileError> {
    let pre = super::lex::preprocess(src)?;
    let toks = super::lex::lex(&pre.text)?;
    let items = parse::parse(&toks)?;
    let mut c = Compiler {
        p: Program {
            directives: pre.directives,
            ..Program::default()
        },
        vars: HashMap::new(),
        funcs: HashMap::new(),
        func_defs: Vec::new(),
        loops: Vec::new(),
        cb: None,
        warned: Vec::new(),
    };
    c.run(&items)?;
    let mut p = c.p;
    p.report.sort_by_key(|r| r.1);
    Ok(p)
}

struct Compiler {
    p: Program,
    /// (prefix class, lowercase name) to declaration.
    vars: HashMap<(char, String), usize>,
    /// lowercase name to (code index, declared?).
    funcs: HashMap<String, usize>,
    func_defs: Vec<String>,
    /// Open loops: indices of `continue` jumps to patch, and the loop head.
    loops: Vec<(usize, Vec<usize>)>,
    /// The callback being compiled (`None` inside a function).
    cb: Option<Cb>,
    warned: Vec<(u32, String)>,
}

fn err<T>(line: u32, msg: impl Into<String>) -> Result<T, CompileError> {
    Err(CompileError::new(line, msg))
}

fn ty_of_prefix(p: char) -> (Ty, bool) {
    match p {
        '$' => (Ty::Int, false),
        '%' => (Ty::Int, true),
        '~' => (Ty::Real, false),
        '?' => (Ty::Real, true),
        '@' => (Ty::Str, false),
        _ => (Ty::Str, true),
    }
}

/// The class a prefix's variables share a namespace in: scalars and arrays of one type are
/// separate (`$x` and `%x` are two variables).
fn class(p: char) -> char {
    p
}

impl Compiler {
    fn run(&mut self, items: &[Item]) -> Result<(), CompileError> {
        // multi scripts are refused as a whole (ksp.md Part 6)
        for it in items {
            if let Item::Callback(cb) = it
                && cb.name == "midi_in"
            {
                return err(
                    cb.line,
                    "this is a multi script (on midi_in); multi scripts are not supported and do not run",
                );
            }
        }
        // declarations first, from on init in source order, so every callback sees them
        let mut seen_init = false;
        for it in items {
            if let Item::Callback(cb) = it
                && cb.name == "init"
            {
                if seen_init {
                    return err(cb.line, "a second `on init`");
                }
                seen_init = true;
                self.collect(&cb.body)?;
            }
        }
        for it in items {
            match it {
                Item::Function(f) => {
                    let key = f.name.to_ascii_lowercase();
                    if self.funcs.contains_key(&key) {
                        return err(f.line, format!("a second function named {}", f.name));
                    }
                    if names::sig_of(&f.name).is_some() {
                        return err(f.line, format!("{} is a built-in command", f.name));
                    }
                    self.cb = None;
                    let idx = self.p.codes.len();
                    self.p.codes.push(Vec::new());
                    self.func_defs.push(key.clone());
                    let code = self.block(&f.body, Vec::new())?;
                    self.p.codes[idx] = code;
                    self.funcs.insert(key, idx);
                }
                Item::Callback(cb) => self.callback(cb)?,
            }
        }
        Ok(())
    }

    fn callback(&mut self, cb: &CallbackDef) -> Result<(), CompileError> {
        let kind = match cb.name.as_str() {
            "init" => Cb::Init,
            "note" => Cb::Note,
            "release" => Cb::Release,
            "controller" => Cb::Controller,
            "ui_control" => Cb::UiControl,
            "ui_controls" => Cb::UiControls,
            "persistence_changed" => Cb::PersistenceChanged,
            other => {
                if !super::k8::K8_CALLBACKS.contains(&other) {
                    return err(cb.line, format!("unknown callback `on {other}`"));
                }
                // unsupported: compiled (so its names reach the report), never run
                self.p.report.push((format!("on {other}"), cb.line));
                self.cb = None;
                let _ = self.block(&cb.body, Vec::new())?;
                return Ok(());
            }
        };
        self.cb = Some(kind);
        let code = self.block(&cb.body, Vec::new())?;
        let idx = self.p.codes.len();
        self.p.codes.push(code);
        if kind == Cb::UiControl {
            let Some((prefix, name)) = &cb.widget else {
                return err(
                    cb.line,
                    "`on ui_control` needs its widget: on ui_control ($name)",
                );
            };
            let d = self.lookup(*prefix, name, cb.line)?;
            let VarKind::Widget(w) = self.p.decls[d].kind else {
                return err(cb.line, format!("{prefix}{name} is not a widget"));
            };
            if self.p.ui_callbacks.insert(w, idx).is_some() {
                return err(
                    cb.line,
                    format!("a second `on ui_control ({prefix}{name})`"),
                );
            }
        } else {
            if cb.widget.is_some() {
                return err(cb.line, format!("`on {}` takes no widget", cb.name));
            }
            if self.p.callbacks.insert(kind, idx).is_some() {
                return err(cb.line, format!("a second `on {}`", cb.name));
            }
        }
        Ok(())
    }

    // ---------------------------------------------------------------- declarations

    fn collect(&mut self, body: &[Stmt]) -> Result<(), CompileError> {
        for s in body {
            match s {
                Stmt::Declare { .. } => self.declare(s)?,
                Stmt::If {
                    then, otherwise, ..
                } => {
                    self.collect(then)?;
                    self.collect(otherwise)?;
                }
                Stmt::While { body, .. } => self.collect(body)?,
                Stmt::Select { cases, .. } => {
                    for c in cases {
                        self.collect(&c.body)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn const_int(&mut self, e: &Expr) -> Result<i32, CompileError> {
        let line = e.line();
        match self.expr(e)? {
            (E::I(v), Ty::Int) => Ok(v),
            _ => err(line, "this must be a constant integer expression"),
        }
    }

    fn declare(&mut self, s: &Stmt) -> Result<(), CompileError> {
        let Stmt::Declare {
            kind,
            prefix,
            name,
            size,
            args,
            init,
            line,
        } = s
        else {
            return Ok(());
        };
        let line = *line;
        let (ty, is_array) = ty_of_prefix(*prefix);
        let key = (class(*prefix), name.to_ascii_lowercase());
        if self.vars.contains_key(&key) {
            return err(line, format!("{prefix}{name} is declared twice"));
        }
        if names::builtin_var(*prefix, name).is_some()
            || names::builtin_array(*prefix, name).is_some()
            || names::constant(*prefix, name).is_some()
            || names::unsupported_var(*prefix, name)
        {
            return err(line, format!("{prefix}{name} is a built-in name"));
        }
        let len = match (is_array, size) {
            (true, Some(e)) => {
                let n = self.const_int(e)?;
                if !(1..=1_000_000).contains(&n) {
                    return err(line, format!("an array has 1 to 1000000 cells, not {n}"));
                }
                Some(n as usize)
            }
            (true, None) => {
                return err(
                    line,
                    format!("{prefix}{name} needs a size: {prefix}{name}[N]"),
                );
            }
            (false, Some(_)) => return err(line, format!("{prefix}{name} is not an array type")),
            (false, None) => None,
        };
        let mut vkind = VarKind::Plain;
        let mut value = None;
        let mut widget = None;
        match kind {
            DeclKind::Plain => {}
            DeclKind::Const => {
                if is_array || ty == Ty::Str {
                    return err(line, "only integers ($) and reals (~) can be const");
                }
                let Some(e) = init else {
                    return err(line, "a const needs a value: declare const $NAME := …");
                };
                let v = match self.expr(e)? {
                    (E::I(v), Ty::Int) if ty == Ty::Int => super::vm::V::I(v),
                    (E::R(v), Ty::Real) if ty == Ty::Real => super::vm::V::R(v),
                    _ => return err(line, "a const's value must be a constant of its type"),
                };
                value = Some(v);
                vkind = VarKind::Const;
            }
            DeclKind::Polyphonic => {
                if *prefix != '$' {
                    return err(line, "only integers ($) can be polyphonic");
                }
                vkind = VarKind::Poly(self.p.n_poly);
                self.p.n_poly += 1;
            }
            DeclKind::Ui(k) => {
                let wk = match k.as_str() {
                    "knob" => Some(WidgetKind::Knob),
                    "slider" => Some(WidgetKind::Slider),
                    "menu" => Some(WidgetKind::Menu),
                    "button" => Some(WidgetKind::Button),
                    "switch" => Some(WidgetKind::Switch),
                    "label" => Some(WidgetKind::Label),
                    _ => None,
                };
                match wk {
                    Some(wk) => {
                        if *prefix != '$' {
                            return err(line, format!("ui_{k} declares an integer ($) variable"));
                        }
                        let want = match wk {
                            WidgetKind::Knob => 3,
                            WidgetKind::Slider | WidgetKind::Label => 2,
                            _ => 0,
                        };
                        if args.len() != want {
                            return err(
                                line,
                                format!("ui_{k} takes {want} parameters, not {}", args.len()),
                            );
                        }
                        let mut params = Vec::new();
                        for a in args {
                            params.push(self.const_int(a)?);
                        }
                        widget = Some(WidgetDecl {
                            kind: wk,
                            decl: self.p.decls.len(),
                            params,
                        });
                    }
                    None if names::UNSUPPORTED_WIDGETS.contains(&k.as_str()) => {
                        for a in args {
                            let _ = self.expr(a)?;
                        }
                        self.p.report.push((format!("ui_{k}"), line));
                    }
                    None => return err(line, format!("unknown widget ui_{k}")),
                }
            }
        }
        if let Some(w) = widget {
            vkind = VarKind::Widget(self.p.widgets.len());
            self.p.widgets.push(w);
        }
        let slot = match (ty, is_array) {
            (Ty::Int, false) => {
                self.p.n_int += 1;
                self.p.n_int - 1
            }
            (Ty::Real, false) => {
                self.p.n_real += 1;
                self.p.n_real - 1
            }
            (Ty::Str, false) => {
                self.p.n_str += 1;
                self.p.n_str - 1
            }
            (Ty::Int, true) => {
                self.p.iarr.push(len.unwrap_or(1));
                self.p.iarr.len() - 1
            }
            (Ty::Real, true) => {
                self.p.rarr.push(len.unwrap_or(1));
                self.p.rarr.len() - 1
            }
            _ => {
                self.p.sarr.push(len.unwrap_or(1));
                self.p.sarr.len() - 1
            }
        };
        let idx = self.p.decls.len();
        self.p.decls.push(Decl {
            name: name.clone(),
            prefix: *prefix,
            ty,
            len,
            slot,
            kind: vkind,
            line,
            value,
        });
        self.vars.insert(key, idx);
        Ok(())
    }

    fn lookup(&mut self, prefix: char, name: &str, line: u32) -> Result<usize, CompileError> {
        match self.vars.get(&(class(prefix), name.to_ascii_lowercase())) {
            Some(d) => {
                let d = *d;
                let declared = &self.p.decls[d].name;
                if declared != name && !self.warned.iter().any(|w| w.0 == line && w.1 == name) {
                    self.warned.push((line, name.to_string()));
                    self.p.warnings.push((
                        line,
                        format!("{prefix}{name} differs in case from its declaration {prefix}{declared} (line {})", self.p.decls[d].line),
                    ));
                }
                Ok(d)
            }
            None => err(
                line,
                format!("{prefix}{name} is not declared (declare it in on init)"),
            ),
        }
    }

    // ---------------------------------------------------------------- statements

    fn block(&mut self, body: &[Stmt], mut out: Vec<Line>) -> Result<Vec<Line>, CompileError> {
        for s in body {
            self.stmt(s, &mut out)?;
        }
        Ok(out)
    }

    fn stmt(&mut self, s: &Stmt, out: &mut Vec<Line>) -> Result<(), CompileError> {
        match s {
            Stmt::Declare { line, .. } => {
                if self.cb != Some(Cb::Init) {
                    return err(*line, "declare is allowed only in on init");
                }
                self.declare_code(s, out)
            }
            Stmt::Assign {
                target,
                value,
                line,
            } => {
                let lv = self.lvalue(target)?;
                let want = lv_ty(&lv, &self.p);
                let (e, t) = self.expr(value)?;
                let e = coerce(e, t, want, *line)?;
                out.push(Line {
                    op: Op::Assign(lv, e),
                    line: *line,
                });
                Ok(())
            }
            Stmt::If {
                cond,
                then,
                otherwise,
                line,
            } => {
                let c = self.cond(cond)?;
                let at = out.len();
                out.push(Line {
                    op: Op::JumpIfNot(c, 0),
                    line: *line,
                });
                for s in then {
                    self.stmt(s, out)?;
                }
                if otherwise.is_empty() {
                    let end = out.len();
                    patch(&mut out[at], end);
                } else {
                    let jump = out.len();
                    out.push(Line {
                        op: Op::Jump(0),
                        line: *line,
                    });
                    let else_at = out.len();
                    patch(&mut out[at], else_at);
                    for s in otherwise {
                        self.stmt(s, out)?;
                    }
                    let end = out.len();
                    patch(&mut out[jump], end);
                }
                Ok(())
            }
            Stmt::Select { value, cases, line } => {
                let (v, t) = self.expr(value)?;
                let v = coerce(v, t, Ty::Int, *line)?;
                let at = out.len();
                out.push(Line {
                    op: Op::Select(v, Vec::new(), 0),
                    line: *line,
                });
                let mut table = Vec::new();
                let mut ends = Vec::new();
                for c in cases {
                    let lo = self.const_int(&c.lo)?;
                    let hi = match &c.hi {
                        Some(h) => self.const_int(h)?,
                        None => lo,
                    };
                    table.push((lo, hi, out.len()));
                    for s in &c.body {
                        self.stmt(s, out)?;
                    }
                    ends.push(out.len());
                    out.push(Line {
                        op: Op::Jump(0),
                        line: c.line,
                    });
                }
                let end = out.len();
                for j in ends {
                    patch(&mut out[j], end);
                }
                out[at].op = match std::mem::replace(&mut out[at].op, Op::Exit) {
                    Op::Select(v, _, _) => Op::Select(v, table, end),
                    o => o,
                };
                Ok(())
            }
            Stmt::While { cond, body, line } => {
                let head = out.len();
                let c = self.cond(cond)?;
                out.push(Line {
                    op: Op::JumpIfNot(c, 0),
                    line: *line,
                });
                self.loops.push((head, Vec::new()));
                for s in body {
                    self.stmt(s, out)?;
                }
                out.push(Line {
                    op: Op::Jump(head),
                    line: *line,
                });
                let end = out.len();
                patch(&mut out[head], end);
                let (_, conts) = self.loops.pop().expect("pushed");
                for j in conts {
                    patch(&mut out[j], head);
                }
                Ok(())
            }
            Stmt::Continue(line) => {
                if self.loops.is_empty() {
                    return err(*line, "continue is allowed only inside while");
                }
                let at = out.len();
                out.push(Line {
                    op: Op::Jump(0),
                    line: *line,
                });
                self.loops.last_mut().expect("checked").1.push(at);
                Ok(())
            }
            Stmt::Exit(line) => {
                out.push(Line {
                    op: Op::Exit,
                    line: *line,
                });
                Ok(())
            }
            Stmt::CallFn(name, line) => {
                let key = name.to_ascii_lowercase();
                match self.funcs.get(&key) {
                    Some(f) => {
                        out.push(Line {
                            op: Op::Call(*f),
                            line: *line,
                        });
                        Ok(())
                    }
                    None if self.func_defs.last() == Some(&key) && self.cb.is_none() => err(
                        *line,
                        format!("function {name} calls itself; recursion is not allowed"),
                    ),
                    None => err(
                        *line,
                        format!(
                            "function {name} is not declared above this call (declare functions before the code that calls them)"
                        ),
                    ),
                }
            }
            Stmt::Command { name, args, line } => {
                if name.eq_ignore_ascii_case("wait") {
                    if args.len() != 1 {
                        return err(*line, "wait takes one argument (microseconds)");
                    }
                    let (e, t) = self.expr(&args[0])?;
                    let e = coerce(e, t, Ty::Int, *line)?;
                    out.push(Line {
                        op: Op::Wait(e),
                        line: *line,
                    });
                    return Ok(());
                }
                match self.call(name, args, *line, true)? {
                    (E::Call(f, a, _), _) => out.push(Line {
                        op: Op::Exec(f, a),
                        line: *line,
                    }),
                    (E::Unsupported(u, _, _), _) => out.push(Line {
                        op: Op::Unsupported(u),
                        line: *line,
                    }),
                    _ => return err(*line, format!("{name} is not a statement")),
                }
                Ok(())
            }
        }
    }

    /// The run-time part of a declaration: its `:=` value or initializer list, and the log
    /// line of an unsupported widget.
    fn declare_code(&mut self, s: &Stmt, out: &mut Vec<Line>) -> Result<(), CompileError> {
        let Stmt::Declare {
            kind,
            prefix,
            name,
            init,
            line,
            ..
        } = s
        else {
            return Ok(());
        };
        let d = self.lookup(*prefix, name, *line)?;
        if let DeclKind::Ui(k) = kind
            && names::UNSUPPORTED_WIDGETS.contains(&k.as_str())
        {
            let u = self.unsupported_name(format!("ui_{k}"), *line);
            out.push(Line {
                op: Op::Unsupported(u),
                line: *line,
            });
        }
        if matches!(kind, DeclKind::Const) {
            return Ok(());
        }
        let Some(init) = init else {
            return Ok(());
        };
        let decl = self.p.decls[d].clone();
        if decl.ty == Ty::Str {
            return err(
                *line,
                "strings cannot be given a value on their declaration line",
            );
        }
        let items: Vec<&Expr> = match init {
            Expr::List(items, _) => items.iter().collect(),
            e => vec![e],
        };
        if decl.len.is_none() && items.len() != 1 {
            return err(*line, "a variable takes one value");
        }
        if let Some(n) = decl.len
            && items.len() > n
        {
            return err(*line, format!("{} values for {n} cells", items.len()));
        }
        let mut vals = Vec::new();
        for it in items {
            let (e, t) = self.expr(it)?;
            vals.push(coerce(e, t, decl.ty, *line)?);
        }
        out.push(Line {
            op: Op::Init(d, vals),
            line: *line,
        });
        Ok(())
    }

    fn unsupported_name(&mut self, name: String, line: u32) -> usize {
        if !self.p.report.iter().any(|r| r.0 == name && r.1 == line) {
            self.p.report.push((name.clone(), line));
        }
        self.p.unsupported.push((name, line));
        self.p.unsupported.len() - 1
    }

    fn lvalue(&mut self, e: &Expr) -> Result<LV, CompileError> {
        let Expr::Var {
            prefix,
            name,
            index,
            line,
        } = e
        else {
            return err(e.line(), "expected a variable");
        };
        let line = *line;
        if names::builtin_var(*prefix, name).is_some()
            || names::builtin_array(*prefix, name).is_some()
            || names::constant(*prefix, name).is_some()
            || (names::unsupported_var(*prefix, name)
                && !self
                    .vars
                    .contains_key(&(class(*prefix), name.to_ascii_lowercase())))
        {
            return err(
                line,
                format!("{prefix}{name} is a built-in and cannot be assigned"),
            );
        }
        let d = self.lookup(*prefix, name, line)?;
        let decl = self.p.decls[d].clone();
        if let VarKind::Const = decl.kind {
            return err(line, format!("{prefix}{name} is a constant"));
        }
        match (decl.len, index) {
            (Some(_), Some(i)) => {
                let (ie, it) = self.expr(i)?;
                let ie = coerce(ie, it, Ty::Int, line)?;
                Ok(match decl.ty {
                    Ty::Int => LV::IElem(decl.slot, ie),
                    Ty::Real => LV::RElem(decl.slot, ie),
                    _ => LV::SElem(decl.slot, ie),
                })
            }
            (Some(_), None) => err(
                line,
                format!("{prefix}{name} is an array: give a cell, {prefix}{name}[i]"),
            ),
            (None, Some(_)) => err(line, format!("{prefix}{name} is not an array")),
            (None, None) => {
                if let VarKind::Poly(p) = decl.kind {
                    self.check_poly(line)?;
                    return Ok(LV::Poly(p));
                }
                Ok(match decl.ty {
                    Ty::Int => LV::Int(decl.slot),
                    Ty::Real => LV::Real(decl.slot),
                    _ => LV::Str(decl.slot),
                })
            }
        }
    }

    fn check_poly(&self, line: u32) -> Result<(), CompileError> {
        match self.cb {
            Some(Cb::Note) | Some(Cb::Release) | None => Ok(()),
            Some(_) => err(
                line,
                "polyphonic variables may be used only in on note and on release",
            ),
        }
    }

    fn cond(&mut self, e: &Expr) -> Result<E, CompileError> {
        let line = e.line();
        match self.expr(e)? {
            (c, Ty::Bool) => Ok(c),
            _ => err(
                line,
                "a condition must be a comparison or a boolean expression",
            ),
        }
    }

    // ---------------------------------------------------------------- expressions

    pub fn expr(&mut self, e: &Expr) -> Result<(E, Ty), CompileError> {
        match e {
            Expr::Int(v, line) => {
                if *v < i32::MIN as i64 || *v > i32::MAX as i64 {
                    return err(*line, format!("{v} is outside the 32-bit integer range"));
                }
                Ok((E::I(*v as i32), Ty::Int))
            }
            Expr::Real(v, _) => Ok((E::R(*v), Ty::Real)),
            Expr::Str(s, _) => Ok((E::S(s.clone()), Ty::Str)),
            Expr::List(_, line) => err(*line, "a list of values only initializes an array"),
            Expr::Bare(w, line) => err(
                *line,
                format!("`{w}` is not a value (variables need their $, %, ~, ?, @ or ! prefix)"),
            ),
            Expr::Var {
                prefix,
                name,
                index,
                line,
            } => self.var(*prefix, name, index.as_deref(), *line),
            Expr::Call { name, args, line } => self.call(name, args, *line, false),
            Expr::Unary(op, x, line) => {
                let (x, t) = self.expr(x)?;
                let line = *line;
                match (op, t) {
                    (UnOp::Neg, Ty::Int) => Ok((fold_un(Un::INeg, x, line), Ty::Int)),
                    (UnOp::Neg, Ty::Real) => Ok((fold_un(Un::RNeg, x, line), Ty::Real)),
                    (UnOp::BitNot, Ty::Int) => Ok((fold_un(Un::BitNot, x, line), Ty::Int)),
                    (UnOp::Not, Ty::Bool) => Ok((E::Un(Un::Not, Box::new(x), line), Ty::Bool)),
                    (UnOp::Not, _) => err(line, "`not` takes a condition"),
                    (_, Ty::Any) => Ok((x, Ty::Int)),
                    _ => err(line, "this operator takes a number"),
                }
            }
            Expr::Bin(op, l, r, line) => {
                let line = *line;
                let (l, lt) = self.expr(l)?;
                let (r, rt) = self.expr(r)?;
                self.binary(*op, l, lt, r, rt, line)
            }
        }
    }

    fn binary(
        &mut self,
        op: BinOp,
        l: E,
        lt: Ty,
        r: E,
        rt: Ty,
        line: u32,
    ) -> Result<(E, Ty), CompileError> {
        use BinOp::*;
        // an unsupported call takes the type its neighbour needs
        let (l, lt) = match (lt, rt) {
            (Ty::Any, t) if t != Ty::Any && t != Ty::Bool => (retype(l, t), t),
            (Ty::Any, _) => (retype(l, Ty::Int), Ty::Int),
            _ => (l, lt),
        };
        let (r, rt) = match (rt, lt) {
            (Ty::Any, t) if t != Ty::Bool => (retype(r, t), t),
            (Ty::Any, _) => (retype(r, Ty::Int), Ty::Int),
            _ => (r, rt),
        };
        match op {
            Concat => {
                if lt == Ty::Bool || rt == Ty::Bool {
                    return err(line, "`&` joins text and numbers, not conditions");
                }
                Ok((fold_bin(Bin::Concat, l, r, line), Ty::Str))
            }
            And | Or | Xor => {
                if lt != Ty::Bool || rt != Ty::Bool {
                    return err(
                        line,
                        "and, or and xor join conditions (use .and. .or. .xor. for bits)",
                    );
                }
                let b = match op {
                    And => Bin::And,
                    Or => Bin::Or,
                    _ => Bin::Xor,
                };
                Ok((E::Bin(b, Box::new(l), Box::new(r), line), Ty::Bool))
            }
            Eq | Ne | Lt | Gt | Le | Ge => match (lt, rt) {
                (Ty::Int, Ty::Int) => {
                    Ok((E::Bin(Bin::I(op), Box::new(l), Box::new(r), line), Ty::Bool))
                }
                (Ty::Real, Ty::Real) => {
                    Ok((E::Bin(Bin::R(op), Box::new(l), Box::new(r), line), Ty::Bool))
                }
                (Ty::Str, Ty::Str) if matches!(op, Eq | Ne) => {
                    Ok((E::Bin(Bin::S(op), Box::new(l), Box::new(r), line), Ty::Bool))
                }
                (Ty::Int, Ty::Real) | (Ty::Real, Ty::Int) => err(
                    line,
                    "an integer and a real cannot be compared directly; convert one with real() or int()",
                ),
                _ => err(line, "these two values cannot be compared"),
            },
            BitAnd | BitOr | BitXor => {
                if lt != Ty::Int || rt != Ty::Int {
                    return err(line, ".and. .or. .xor. take integers");
                }
                Ok((fold_bin(Bin::I(op), l, r, line), Ty::Int))
            }
            Add | Sub | Mul | Div | Mod => match (lt, rt) {
                (Ty::Int, Ty::Int) => Ok((fold_bin(Bin::I(op), l, r, line), Ty::Int)),
                (Ty::Real, Ty::Real) => Ok((fold_bin(Bin::R(op), l, r, line), Ty::Real)),
                (Ty::Int, Ty::Real) | (Ty::Real, Ty::Int) => err(
                    line,
                    "an integer and a real cannot be mixed; convert one with real() or int()",
                ),
                _ => err(line, "arithmetic takes numbers"),
            },
        }
    }

    fn var(
        &mut self,
        prefix: char,
        name: &str,
        index: Option<&Expr>,
        line: u32,
    ) -> Result<(E, Ty), CompileError> {
        if let Some(b) = names::builtin_var(prefix, name) {
            if index.is_some() {
                return err(line, format!("{prefix}{name} is not an array"));
            }
            return Ok((E::BVar(b, line), Ty::Int));
        }
        if let Some(a) = names::builtin_array(prefix, name) {
            let Some(i) = index else {
                return err(line, format!("{prefix}{name} is an array: give a cell"));
            };
            let (ie, it) = self.expr(i)?;
            let ie = coerce(ie, it, Ty::Int, line)?;
            return Ok((E::BElem(a, Box::new(ie), line), Ty::Int));
        }
        if let Some(c) = names::constant(prefix, name) {
            if index.is_some() {
                return err(line, format!("{prefix}{name} is not an array"));
            }
            return Ok(match c {
                names::Const::Int(v) => (E::I(v), Ty::Int),
                names::Const::Real(v) => (E::R(v), Ty::Real),
            });
        }
        let key = (class(prefix), name.to_ascii_lowercase());
        if !self.vars.contains_key(&key) && names::unsupported_var(prefix, name) {
            if let Some(i) = index {
                let _ = self.expr(i)?;
            }
            let (ty, _) = ty_of_prefix(prefix);
            let full = format!("{prefix}{}", name.to_ascii_uppercase());
            let reserved = names::RESERVED_PREFIXES
                .iter()
                .any(|p| name.to_ascii_uppercase().starts_with(p));
            if reserved && prefix == '$' {
                // a constant: a distinct value, logged by the command it reaches
                let k = match self.p.unsupported_consts.iter().position(|n| *n == full) {
                    Some(k) => k,
                    None => {
                        self.p.unsupported_consts.push(full.clone());
                        self.p.unsupported_consts.len() - 1
                    }
                };
                if !self.p.report.iter().any(|r| r.0 == full && r.1 == line) {
                    self.p.report.push((full, line));
                }
                return Ok((E::I(names::UNSUPPORTED_BASE + k as i32), Ty::Int));
            }
            let u = self.unsupported_name(full, line);
            return Ok((E::Unsupported(u, ty, line), ty));
        }
        let d = self.lookup(prefix, name, line)?;
        let decl = self.p.decls[d].clone();
        if let Some(v) = &decl.value {
            return Ok(match v {
                super::vm::V::I(v) => (E::I(*v), Ty::Int),
                super::vm::V::R(v) => (E::R(*v), Ty::Real),
                _ => (E::I(0), Ty::Int),
            });
        }
        match (decl.len, index) {
            (Some(_), Some(i)) => {
                let (ie, it) = self.expr(i)?;
                let ie = Box::new(coerce(ie, it, Ty::Int, line)?);
                Ok(match decl.ty {
                    Ty::Int => (E::IElem(decl.slot, ie, line), Ty::Int),
                    Ty::Real => (E::RElem(decl.slot, ie, line), Ty::Real),
                    _ => (E::SElem(decl.slot, ie, line), Ty::Str),
                })
            }
            (Some(_), None) => err(
                line,
                format!("{prefix}{name} is an array: give a cell, {prefix}{name}[i]"),
            ),
            (None, Some(_)) => err(line, format!("{prefix}{name} is not an array")),
            (None, None) => {
                if let VarKind::Poly(p) = decl.kind {
                    self.check_poly(line)?;
                    return Ok((E::Poly(p, line), Ty::Int));
                }
                Ok(match decl.ty {
                    Ty::Int => (E::Int(decl.slot), Ty::Int),
                    Ty::Real => (E::Real(decl.slot), Ty::Real),
                    _ => (E::Str(decl.slot), Ty::Str),
                })
            }
        }
    }

    fn call(
        &mut self,
        name: &str,
        args: &[Expr],
        line: u32,
        statement: bool,
    ) -> Result<(E, Ty), CompileError> {
        let Some(sig) = names::sig_of(name) else {
            let lower = name.to_ascii_lowercase();
            if super::k8::K8_COMMANDS.contains(&lower.as_str()) {
                // unsupported: its arguments still compile; a bare word is allowed only as a
                // PGS key (ksp.md Part 6)
                for a in args {
                    match a {
                        Expr::Bare(w, l) if !lower.starts_with("pgs_") => {
                            return err(*l, format!("`{w}` is not a value"));
                        }
                        Expr::Bare(..) => {}
                        // a whole array or a widget as an argument (load_array(%a, …))
                        Expr::Var {
                            prefix,
                            name: vn,
                            index: None,
                            line: vl,
                        } if self
                            .vars
                            .contains_key(&(class(*prefix), vn.to_ascii_lowercase())) =>
                        {
                            let _ = self.lookup(*prefix, vn, *vl)?;
                        }
                        a => {
                            let _ = self.expr(a)?;
                        }
                    }
                }
                let u = self.unsupported_name(lower, line);
                return Ok((E::Unsupported(u, Ty::Any, line), Ty::Any));
            }
            if self.funcs.contains_key(&lower) {
                return err(
                    line,
                    format!("{name} is a function: run it with call {name}"),
                );
            }
            return err(line, format!("unknown command {name}"));
        };
        if sig.f == Fn::Wait {
            return err(line, "wait() is a statement of its own");
        }
        if !statement && sig.ret == Ret::Void {
            return err(line, format!("{} returns no value", sig.name));
        }
        if let Some(cb) = self.cb {
            let ok = match sig.allowed {
                Allowed::Anywhere => true,
                Allowed::InitOnly => cb == Cb::Init,
                Allowed::NoteRelease => matches!(cb, Cb::Note | Cb::Release),
                Allowed::NoteOnly => cb == Cb::Note,
            };
            if !ok {
                let where_ = match sig.allowed {
                    Allowed::InitOnly => "on init",
                    Allowed::NoteRelease => "on note and on release",
                    _ => "on note",
                };
                return err(line, format!("{} is allowed only in {where_}", sig.name));
            }
        }
        let max = sig.args.len();
        let min = max - sig.optional;
        if args.len() < min || args.len() > max {
            let n = if min == max {
                format!("{max}")
            } else {
                format!("{min} or {max}")
            };
            return err(
                line,
                format!("{} takes {n} arguments, not {}", sig.name, args.len()),
            );
        }
        let mut out = Vec::new();
        let mut n_ty: Option<Ty> = None;
        for (a, kind) in args.iter().zip(sig.args) {
            let al = a.line();
            match kind {
                A::I | A::R | A::S => {
                    let want = match kind {
                        A::I => Ty::Int,
                        A::R => Ty::Real,
                        _ => Ty::Str,
                    };
                    let (e, t) = self.expr(a)?;
                    out.push(Arg::E(coerce(e, t, want, al).map_err(|_| {
                        CompileError::new(al, format!("{} takes {} here", sig.name, want.name()))
                    })?));
                }
                A::N => {
                    let (e, t) = self.expr(a)?;
                    let t = if t == Ty::Any {
                        n_ty.unwrap_or(Ty::Int)
                    } else {
                        t
                    };
                    if !matches!(t, Ty::Int | Ty::Real) {
                        return err(al, format!("{} takes a number", sig.name));
                    }
                    if let Some(prev) = n_ty
                        && prev != t
                    {
                        return err(
                            al,
                            format!(
                                "{} takes numbers of one type (integers or reals, not both)",
                                sig.name
                            ),
                        );
                    }
                    n_ty = Some(t);
                    out.push(Arg::E(retype(e, t)));
                }
                A::Any => {
                    let (e, t) = self.expr(a)?;
                    if t == Ty::Bool {
                        return err(al, format!("{} takes a value, not a condition", sig.name));
                    }
                    out.push(Arg::E(retype(e, if t == Ty::Any { Ty::Int } else { t })));
                }
                A::Var | A::Widget => {
                    let Expr::Var {
                        prefix,
                        name: vn,
                        index: None,
                        ..
                    } = a
                    else {
                        return err(al, format!("{} takes a variable", sig.name));
                    };
                    let d = self.lookup(*prefix, vn, al)?;
                    if *kind == A::Widget && !matches!(self.p.decls[d].kind, VarKind::Widget(_)) {
                        return err(al, format!("{prefix}{vn} is not a widget"));
                    }
                    out.push(Arg::Var(d));
                }
                A::LInt => {
                    let lv = self.lvalue(a)?;
                    if lv_ty(&lv, &self.p) != Ty::Int {
                        return err(al, format!("{} takes an integer variable", sig.name));
                    }
                    out.push(Arg::L(lv));
                }
            }
        }
        let ret = match sig.ret {
            Ret::Void => Ty::Int,
            Ret::T(t) => t,
            Ret::SameN => n_ty.unwrap_or(Ty::Int),
        };
        // inc/dec are assignments
        if matches!(sig.f, Fn::Inc | Fn::Dec) {
            return Ok((E::Call(sig.f, out, line), Ty::Int));
        }
        // fold the pure conversions of constants (array sizes like [real(…)] are rare; keep
        // it simple: only real()/int() on literals)
        Ok((E::Call(sig.f, out, line), ret))
    }
}

fn patch(l: &mut Line, to: usize) {
    match &mut l.op {
        Op::Jump(t) | Op::JumpIfNot(_, t) => *t = to,
        _ => {}
    }
}

fn lv_ty(lv: &LV, _p: &Program) -> Ty {
    match lv {
        LV::Int(_) | LV::Poly(_) | LV::IElem(..) => Ty::Int,
        LV::Real(_) | LV::RElem(..) => Ty::Real,
        LV::Str(_) | LV::SElem(..) => Ty::Str,
    }
}

/// Gives an unsupported call (type `Any`) the type `t`.
fn retype(e: E, t: Ty) -> E {
    match e {
        E::Unsupported(u, Ty::Any, l) => E::Unsupported(u, t, l),
        e => e,
    }
}

fn coerce(e: E, t: Ty, want: Ty, line: u32) -> Result<E, CompileError> {
    if t == want {
        return Ok(e);
    }
    if t == Ty::Any {
        return Ok(retype(e, want));
    }
    let hint = match (t, want) {
        (Ty::Int, Ty::Real) => "; convert it with real()",
        (Ty::Real, Ty::Int) => "; convert it with int()",
        (Ty::Bool, _) => "; a comparison is not a value",
        _ => "",
    };
    err(
        line,
        format!("expected {}, found {}{hint}", want.name(), t.name()),
    )
}

fn fold_un(u: Un, x: E, line: u32) -> E {
    match (u, &x) {
        (Un::INeg, E::I(v)) => E::I(v.wrapping_neg()),
        (Un::RNeg, E::R(v)) => E::R(-v),
        (Un::BitNot, E::I(v)) => E::I(!v),
        _ => E::Un(u, Box::new(x), line),
    }
}

/// Folds integer arithmetic of two constants (so `[$SIZE * 2]` is a constant size).
fn fold_bin(b: Bin, l: E, r: E, line: u32) -> E {
    if let (Bin::I(op), E::I(a), E::I(c)) = (b, &l, &r) {
        let (a, c) = (*a, *c);
        let v = match op {
            BinOp::Add => Some(a.wrapping_add(c)),
            BinOp::Sub => Some(a.wrapping_sub(c)),
            BinOp::Mul => Some(a.wrapping_mul(c)),
            BinOp::Div if c != 0 => Some(a.wrapping_div(c)),
            BinOp::Mod if c != 0 => Some(a.wrapping_rem(c)),
            BinOp::BitAnd => Some(a & c),
            BinOp::BitOr => Some(a | c),
            BinOp::BitXor => Some(a ^ c),
            _ => None,
        };
        if let Some(v) = v {
            return E::I(v);
        }
    }
    if let (Bin::R(op), E::R(a), E::R(c)) = (b, &l, &r) {
        let v = match op {
            BinOp::Add => Some(a + c),
            BinOp::Sub => Some(a - c),
            BinOp::Mul => Some(a * c),
            BinOp::Div => Some(a / c),
            _ => None,
        };
        if let Some(v) = v {
            return E::R(v);
        }
    }
    E::Bin(b, Box::new(l), Box::new(r), line)
}
