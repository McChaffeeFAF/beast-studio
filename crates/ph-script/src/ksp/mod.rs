//! The KSP engine (M3b/T5): Kontakt Script Processor scripts compiled to a flat instruction
//! form and interpreted on the script thread. Implemented from `docs/formats/ksp.md` and
//! `docs/parity/ksp.md` only (clean room).
//!
//! - [`lex`]: the preprocessor and tokens.
//! - [`parse`]: the syntax tree.
//! - [`compile`]: names, types and callback rules checked; flat instruction lists emitted.
//! - [`vm`]: the interpreter, the event table, `wait()`, the built-in commands.
//! - [`names`]: the built-in commands, variables and constants Beast supports, and the
//!   unsupported names it logs.
//!
//! A script that does not compile is a script error with its line: the instrument plays
//! unscripted. Unsupported names compile and are logged by name with their line, once when
//! the script loads (one line listing them all) and when reached.

pub mod compile;
pub mod k8;
pub mod lex;
pub mod names;
pub mod parse;
pub mod vm;

#[cfg(test)]
mod tests;

use crate::engine::{Budget, Ctx, ScriptEngine, ScriptError};
use crate::types::*;
use std::collections::HashMap;
use std::rc::Rc;

/// A compile error: the line it is on and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompileError {
    pub line: u32,
    pub message: String,
}

impl CompileError {
    pub fn new(line: u32, message: impl Into<String>) -> CompileError {
        CompileError {
            line,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

/// A value type. `Any` is the type of an unsupported command's result (it takes the type
/// its use needs).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Ty {
    Int,
    Real,
    Str,
    Bool,
    Any,
}

impl Ty {
    pub fn name(self) -> &'static str {
        match self {
            Ty::Int => "an integer",
            Ty::Real => "a real",
            Ty::Str => "a string",
            Ty::Bool => "a condition",
            Ty::Any => "a value",
        }
    }
}

/// A declared widget (the seam for M3b/T6, the generated UI): what the script declared and
/// set on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    /// The variable name without its prefix (the instrument control of the same name is
    /// bound to it).
    pub name: String,
    /// `knob`, `slider`, `menu`, `button`, `switch` or `label`.
    pub kind: &'static str,
    pub min: i32,
    pub max: i32,
    /// A knob's display ratio (its third parameter); 1 otherwise.
    pub ratio: i32,
    /// A label's (width, height) in grid units.
    pub size: Option<(i32, i32)>,
    pub value: i32,
    pub default: i32,
    /// A menu's (text, value) items.
    pub menu: Vec<(String, i32)>,
    pub label: String,
    pub text: String,
    /// A `$KNOB_UNIT_*` value (0 none).
    pub unit: i32,
    pub help: String,
    pub short_name: String,
    pub automation_name: String,
    pub automatable: bool,
    pub automation_id: i32,
    pub hidden: bool,
    pub persistent: bool,
    /// The instrument control bound to it.
    pub control: Option<u32>,
    /// `[x, y, width, height]` from `$CONTROL_PAR_POS_X/_Y`, `_WIDTH`, `_HEIGHT`, when the
    /// script placed it (`POS_X` or `POS_Y` set); a width or height of 0 was not given
    /// (M3b/T6: the generated skin).
    pub position: Option<[i32; 4]>,
    pub line: u32,
}

/// The widgets a script declares that have no control kind (`ui_table`, `ui_xy`, ...,
/// ksp.md Part 6): `(ui_<kind>, line)` in line order. Empty when the script does not
/// compile (M3b/T6: the import report lists them).
pub fn skipped_widgets(source: &str) -> Vec<(String, u32)> {
    let Ok(prog) = compile::compile(source) else {
        return Vec::new();
    };
    prog.report
        .into_iter()
        .filter(|(n, _)| {
            n.strip_prefix("ui_")
                .is_some_and(|k| names::UNSUPPORTED_WIDGETS.contains(&k))
        })
        .collect()
}

/// The widgets a script declares, after its `on init` ran against `info` (for T6's
/// generated UI). `Err` is the compile or init error.
pub fn declared_widgets(source: &str, info: &InstrumentInfo) -> Result<Vec<Widget>, String> {
    let mut e = KspEngine::new(source).map_err(|e| e.to_string())?;
    e.set_instrument(info);
    let mut rng = 0u64;
    let mut next_note = 0u32;
    let notes = crate::engine::Notes {
        sounding: HashMap::new(),
    };
    let mut pending = crate::engine::Pending::default();
    let mut log = Vec::new();
    let mut ctx = Ctx {
        now: 0,
        sample_rate: 48_000.0,
        used: 0,
        limit: e.budget.interrupts,
        rng: &mut rng,
        next_note: &mut next_note,
        current: None,
        notes: &notes,
        pending: &mut pending,
        log: &mut log,
    };
    e.init(&mut ctx).map_err(|e| e.message)?;
    Ok(e.widgets())
}

/// One KSP script instance.
/// What a transport reset carries over: persistent values and control values by id.
/// Persistent values, control values, and the control values the host last gave.
type Carried = (
    Vec<(String, PersistentValue)>,
    HashMap<u32, f32>,
    HashMap<u32, f32>,
);

pub struct KspEngine {
    prog: Rc<compile::Program>,
    info: Rc<InstrumentInfo>,
    vm: Option<vm::Vm>,
    budget: Budget,
    /// Values carried over a transport reset (persistent variables and control values).
    carried: Option<Carried>,
    stopped: Option<String>,
    reported: bool,
    /// The script did not compile: init fails with this (and its line).
    broken: Option<CompileError>,
}

impl KspEngine {
    /// Compiles `source`. The error carries its line.
    pub fn new(source: &str) -> Result<KspEngine, CompileError> {
        let prog = compile::compile(source)?;
        Ok(KspEngine {
            prog: Rc::new(prog),
            info: Rc::new(InstrumentInfo::default()),
            vm: None,
            budget: Budget::default(),
            carried: None,
            stopped: None,
            reported: false,
            broken: None,
        })
    }

    /// An engine for a script that does not compile: its init fails with the error and its
    /// line, so the script log shows the line, and the instrument plays unscripted.
    pub fn broken(error: CompileError) -> KspEngine {
        KspEngine {
            prog: Rc::new(compile::Program::default()),
            info: Rc::new(InstrumentInfo::default()),
            vm: None,
            budget: Budget::default(),
            carried: None,
            stopped: None,
            reported: true,
            broken: Some(error),
        }
    }

    /// The widgets declared (after init has run).
    pub fn widgets(&self) -> Vec<Widget> {
        self.vm.as_ref().map(|v| v.widgets()).unwrap_or_default()
    }

    /// Every unsupported name with its line, in line order (the load report).
    pub fn load_report(&self) -> &[(String, u32)] {
        &self.prog.report
    }

    fn report(&mut self, ctx: &mut Ctx<'_>) {
        if self.reported {
            return;
        }
        self.reported = true;
        for (line, w) in &self.prog.warnings {
            ctx.log(LogLevel::Warning, Some(*line), format!("{w} (line {line})"));
        }
        if !self.prog.directives.is_empty() {
            let list: Vec<String> = self
                .prog
                .directives
                .iter()
                .map(|(d, l)| format!("{d} (line {l})"))
                .collect();
            ctx.log(
                LogLevel::Warning,
                Some(self.prog.directives[0].1),
                format!(
                    "approximated: preprocessor conditions are evaluated once at load: {}",
                    list.join(", ")
                ),
            );
        }
        if !self.prog.report.is_empty() {
            let list: Vec<String> = self
                .prog
                .report
                .iter()
                .map(|(n, l)| format!("{n} (line {l})"))
                .collect();
            ctx.log(
                LogLevel::Warning,
                Some(self.prog.report[0].1),
                format!("unsupported, skipped: {}", list.join(", ")),
            );
        }
    }
}

impl ScriptEngine for KspEngine {
    fn language(&self) -> &str {
        "ksp"
    }

    fn init(&mut self, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        if let Some(e) = &self.broken {
            self.stopped = Some("it does not compile".into());
            return Err(ScriptError::new(
                Some(e.line),
                format!(
                    "the KSP script does not compile: {} (line {})",
                    e.message, e.line
                ),
            ));
        }
        self.report(ctx);
        let (saved, controls, told) = match self.carried.take() {
            Some(c) => c,
            None => {
                let controls: HashMap<u32, f32> =
                    self.info.controls.iter().map(|c| (c.id, c.value)).collect();
                (self.info.persistent.clone(), controls.clone(), controls)
            }
        };
        let mut vm = match vm::Vm::new(
            self.prog.clone(),
            self.info.clone(),
            saved,
            controls,
            told,
            self.budget.memory_bytes,
        ) {
            Ok(v) => v,
            Err(why) => {
                self.stopped = Some(why.clone());
                return Err(ScriptError::new(None, why));
            }
        };
        let r = vm.init(ctx);
        if let Some(s) = vm.stopped.clone() {
            self.stopped = Some(s);
        } else if let Err(e) = &r
            && !e.overrun
        {
            self.stopped = Some("its on init failed".into());
        }
        self.vm = Some(vm);
        r
    }

    fn on_event(&mut self, event: &ScriptEvent, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        let Some(vm) = self.vm.as_mut() else {
            return Ok(());
        };
        let r = vm.on_event(event, ctx);
        if let Some(s) = vm.stopped.clone() {
            self.stopped = Some(s);
        }
        r
    }

    /// A transport reset makes the instance new: variables return to their declarations,
    /// waiting callbacks are dropped; persistent variables and control values carry over.
    fn reset(&mut self) {
        if let Some(vm) = self.vm.take()
            && vm.restored()
        {
            self.carried = Some((vm.persistent_values(), vm.controls.clone(), vm.told.clone()));
        }
    }

    fn fresh_on_reset(&self) -> bool {
        true
    }

    fn memory_used(&self) -> usize {
        self.vm.as_ref().map_or(0, |v| v.memory_used())
    }

    fn set_budget(&mut self, budget: Budget) {
        self.budget = budget;
    }

    fn stopped(&self) -> Option<String> {
        self.stopped.clone()
    }

    fn set_instrument(&mut self, info: &InstrumentInfo) {
        self.info = Rc::new(info.clone());
    }

    fn take_persistent(&mut self) -> Option<Vec<(String, PersistentValue)>> {
        self.vm.as_mut().and_then(|v| v.take_persistent())
    }

    fn told_controls(&self) -> Vec<(u32, f32)> {
        self.vm
            .as_ref()
            .map(|v| v.told.iter().map(|(c, x)| (*c, *x)).collect())
            .unwrap_or_default()
    }
}

/// The engine for `create_engine("ksp", …)`: a compile error is the reason, with its line.
pub fn create(source: &str) -> Result<Box<dyn ScriptEngine>, String> {
    Ok(Box::new(
        KspEngine::new(source).unwrap_or_else(KspEngine::broken),
    ))
}
