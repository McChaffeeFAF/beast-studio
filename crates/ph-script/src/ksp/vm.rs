//! The KSP interpreter: runs a [`Program`]'s instruction lists against the host's [`Ctx`].
//!
//! - **Budget:** one interrupt point per instruction executed (a statement, a jump, a loop
//!   pass), charged through [`Ctx::charge`]; past the budget the callback stops and the host
//!   drops what it did.
//! - **`wait()`:** a callback is a [`Run`] (code, position, call stack, event). At a `wait`
//!   it is parked under a timer token; the timer callback resumes it with a fresh budget.
//!   Several runs may be parked at once (KSP callbacks run concurrently, ksp.md §2.2) and
//!   share every ordinary variable; `polyphonic` variables live on their event.
//! - **Events:** KSP event ids are the engine's own (positive, from 1), mapped to the host's
//!   note ids; every event carries the model of ksp.md §3.4 (tune, volume, pan, the zone
//!   flags), its marks, free parameters and polyphonic values.

use super::compile::{Arg, Bin, Cb, E, LV, Line, Op, Program, Un, VarKind, WidgetKind};
use super::names::{self, BArr, BVar, Fn, cp, ep, ev};
use super::parse::BinOp;
use super::{Ty, Widget};
use crate::engine::{Ctx, ScriptError};
use crate::types::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

/// Longest string a variable holds (ksp.md §1.2).
pub const MAX_STRING: usize = 320;
/// Most events the engine keeps at once (oldest released ones go first).
pub const MAX_EVENTS: usize = 4096;
/// Most callbacks parked in `wait()` at once.
pub const MAX_PARKED: usize = 4096;
/// Most values (variables and array cells) that may be persistent: each write-back copies
/// them all.
pub const MAX_PERSISTENT_CELLS: usize = 1 << 16;
/// Deepest chain of `call`s.
const MAX_CALL_DEPTH: usize = 64;
/// Most items one menu holds.
const MAX_MENU_ITEMS: usize = 4096;
/// Timer tokens of parked callbacks.
const WAIT_TOKEN: u64 = 1 << 62;

/// A run-time value.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    I(i32),
    R(f64),
    S(String),
    B(bool),
}

impl V {
    fn int(&self) -> i32 {
        match self {
            V::I(v) => *v,
            V::B(b) => *b as i32,
            _ => 0,
        }
    }
    fn real(&self) -> f64 {
        match self {
            V::R(v) => *v,
            _ => 0.0,
        }
    }
    fn truth(&self) -> bool {
        matches!(self, V::B(true))
    }
    fn text(self) -> String {
        match self {
            V::I(v) => v.to_string(),
            V::R(v) => fmt_real(v),
            V::S(s) => s,
            V::B(b) => (b as i32).to_string(),
        }
    }
}

/// A real as `&` and `message()` show it: up to 6 digits after the point, trailing zeros
/// removed, at least one digit after the point (ksp.md §1.3, Beast decision).
pub fn fmt_real(v: f64) -> String {
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".into()
        } else if v > 0.0 {
            "inf".into()
        } else {
            "-inf".into()
        };
    }
    let mut s = format!("{v:.6}");
    while s.ends_with('0') && !s.ends_with(".0") {
        s.pop();
    }
    if s == "-0.0" {
        s = "0.0".into();
    }
    s
}

/// One callback in progress.
#[derive(Clone, Debug)]
pub struct Run {
    code: usize,
    pc: usize,
    stack: Vec<(usize, usize)>,
    /// The event it handles (`on note`, `on release`).
    ev: Option<i32>,
    cb: Cb,
    id: i32,
    /// It has paused in `wait()` (so `change_note` and friends no longer act).
    waited: bool,
    ui_id: i32,
    cc: i32,
}

/// One note event (ksp.md §3.4, §3.5).
#[derive(Clone, Debug)]
struct Ev {
    note: NoteId,
    key: u8,
    orig_key: u8,
    vel: u8,
    orig_vel: u8,
    rel_vel: u8,
    tune: i32,
    vol: i32,
    pan: i32,
    vol_zone: bool,
    pan_zone: bool,
    pars: [i32; 4],
    marks: i32,
    poly: Vec<i32>,
    generated: bool,
    released: bool,
    /// Released by `note_off()` (its `on release` already ran).
    script_released: bool,
    ignored: bool,
    /// Its release was ignored in `on release` (the note sounds on, ksp.md §2.2).
    release_ignored: bool,
    /// Its key-up arrived.
    key_released: bool,
    runs: u32,
    start: SampleTime,
    orig_tune: f32,
    orig_pan: f32,
    expires: Option<SampleTime>,
    parent: Option<i32>,
    groups: u64,
}

/// A widget's state beyond its variable (the controls-model parameters, ksp.md §4.3).
#[derive(Clone, Debug, Default)]
pub struct WidgetState {
    pub default: i32,
    pub label: String,
    pub text: String,
    pub unit: i32,
    pub help: String,
    pub short_name: String,
    pub automation_name: String,
    pub allow_automation: i32,
    pub automation_id: i32,
    pub custom_id: i32,
    pub hide: i32,
    pub pos: [i32; 4],
    /// `$CONTROL_PAR_POS_X` or `_POS_Y` was set (M3b/T6: the widget is placed on a skin).
    pub pos_set: bool,
    pub menu: Vec<(String, i32)>,
    pub control: Option<u32>,
}

/// The variables.
#[derive(Default)]
struct Store {
    ints: Vec<i32>,
    reals: Vec<f64>,
    strs: Vec<String>,
    iarr: Vec<Vec<i32>>,
    rarr: Vec<Vec<f64>>,
    /// String arrays are sparse: a cell holds memory only once set.
    sarr: Vec<HashMap<u32, String>>,
}

pub enum Flow {
    Done,
    Wait(u64),
}

/// The interpreter's state for one script instance.
pub struct Vm {
    prog: Rc<Program>,
    info: Rc<InstrumentInfo>,
    store: Store,
    widgets: Vec<WidgetState>,
    /// Int slot to widget index.
    widget_of: HashMap<usize, usize>,
    events: BTreeMap<i32, Ev>,
    by_note: HashMap<NoteId, i32>,
    next_ev: i32,
    parked: HashMap<u64, Run>,
    next_token: u64,
    cc: [i32; 130],
    touched: [bool; 130],
    key_down: [bool; 128],
    key_start: [Option<SampleTime>; 128],
    timer_base: SampleTime,
    next_cb: i32,
    /// Persistent declarations, in declaration order.
    persistent: Vec<usize>,
    persistent_dirty: bool,
    /// Saved values to restore at the end of on init (by name).
    saved: Vec<(String, PersistentValue)>,
    /// Current control values by control id.
    pub controls: HashMap<u32, f32>,
    /// The value the host last gave each control ([`ScriptEngine::told_controls`]): unlike
    /// `controls`, never what the script itself set.
    ///
    /// [`ScriptEngine::told_controls`]: crate::ScriptEngine::told_controls
    pub told: HashMap<u32, f32>,
    engine_pars: HashMap<(i32, i32, i32, i32), i32>,
    /// Instrument-level and per-group volume (dB), pan, tune (semitones) set by the script.
    inst_level: [Option<f32>; 3],
    group_level: Vec<[Option<f32>; 3]>,
    once: HashSet<String>,
    /// (line, what) logged in this callback run.
    logged: HashSet<(u32, String)>,
    in_init: bool,
    mem: usize,
    mem_cap: usize,
    pub stopped: Option<String>,
    /// Incoming notes `note_off()` released whose `on release` is still to run.
    releases: Vec<i32>,
    /// The saved values were restored (only then is anything written back).
    restored: bool,
}

fn us_to_frames(us: i64, sr: f64) -> u64 {
    ((us as f64 * sr / 1_000_000.0).ceil() as u64).max(1)
}

fn frames_to_us(f: u64, sr: f64) -> i64 {
    (f as f64 * 1_000_000.0 / sr.max(1.0)) as i64
}

impl Vm {
    pub fn new(
        prog: Rc<Program>,
        info: Rc<InstrumentInfo>,
        saved: Vec<(String, PersistentValue)>,
        controls: HashMap<u32, f32>,
        told: HashMap<u32, f32>,
        mem_cap: usize,
    ) -> Result<Vm, String> {
        let mut need = prog.n_int * 4 + prog.n_real * 8 + prog.n_str * 24;
        for n in &prog.iarr {
            need += n * 4;
        }
        for n in &prog.rarr {
            need += n * 8;
        }
        if need > mem_cap {
            return Err(format!(
                "its variables need {need} bytes, over its memory cap of {mem_cap} bytes"
            ));
        }
        let store = Store {
            ints: vec![0; prog.n_int],
            reals: vec![0.0; prog.n_real],
            strs: vec![String::new(); prog.n_str],
            iarr: prog.iarr.iter().map(|n| vec![0; *n]).collect(),
            rarr: prog.rarr.iter().map(|n| vec![0.0; *n]).collect(),
            sarr: prog.sarr.iter().map(|_| HashMap::new()).collect(),
        };
        let mut widget_of = HashMap::new();
        for (i, w) in prog.widgets.iter().enumerate() {
            widget_of.insert(prog.decls[w.decl].slot, i);
        }
        let widgets = prog
            .widgets
            .iter()
            .map(|_| WidgetState {
                allow_automation: 1,
                automation_id: -1,
                ..WidgetState::default()
            })
            .collect();
        let groups = info.groups.len();
        Ok(Vm {
            prog,
            info,
            store,
            widgets,
            widget_of,
            events: BTreeMap::new(),
            by_note: HashMap::new(),
            next_ev: 1,
            parked: HashMap::new(),
            next_token: 0,
            cc: [0; 130],
            touched: [false; 130],
            key_down: [false; 128],
            key_start: [None; 128],
            timer_base: 0,
            next_cb: 1,
            persistent: Vec::new(),
            persistent_dirty: false,
            saved,
            controls,
            told,
            engine_pars: HashMap::new(),
            inst_level: [None; 3],
            group_level: vec![[None; 3]; groups],
            once: HashSet::new(),
            logged: HashSet::new(),
            in_init: false,
            mem: need,
            mem_cap,
            stopped: None,
            releases: Vec::new(),
            restored: false,
        })
    }

    pub fn memory_used(&self) -> usize {
        self.mem + self.events.len() * 160 + self.parked.len() * 128
    }

    // ------------------------------------------------------------------ logging

    fn log(&mut self, ctx: &mut Ctx<'_>, level: LogLevel, line: u32, what: &str, msg: String) {
        if self.logged.insert((line, what.to_string())) {
            ctx.log(level, Some(line), msg);
        }
    }

    fn warn(&mut self, ctx: &mut Ctx<'_>, line: u32, what: &str, msg: impl Into<String>) {
        let m = msg.into();
        self.log(
            ctx,
            LogLevel::Warning,
            line,
            what,
            format!("{m} (line {line})"),
        );
    }

    fn error(&mut self, ctx: &mut Ctx<'_>, line: u32, what: &str, msg: impl Into<String>) {
        let m = msg.into();
        self.log(
            ctx,
            LogLevel::Error,
            line,
            what,
            format!("{m} (line {line})"),
        );
    }

    fn unsupported(&mut self, ctx: &mut Ctx<'_>, name: &str, line: u32) {
        let msg = format!("unsupported: {name} (line {line})");
        self.log(ctx, LogLevel::Warning, line, name, msg);
    }

    fn once(&mut self, ctx: &mut Ctx<'_>, line: u32, key: &str, msg: String) {
        if self.once.insert(key.to_string()) {
            ctx.log(
                LogLevel::Warning,
                Some(line),
                format!("{msg} (line {line})"),
            );
        }
    }

    /// The unsupported constant `v` stands for, if it is one.
    fn unsupported_const(&self, v: i32) -> Option<&str> {
        if (names::UNSUPPORTED_BASE..=names::UNSUPPORTED_MAX).contains(&v) {
            self.prog
                .unsupported_consts
                .get((v - names::UNSUPPORTED_BASE) as usize)
                .map(|s| s.as_str())
        } else {
            None
        }
    }

    fn mem_check(&mut self) -> Result<(), ScriptError> {
        if self.memory_used() > self.mem_cap {
            self.stopped = Some(format!(
                "it reached its memory cap of {} bytes",
                self.mem_cap
            ));
            return Err(ScriptError::new(
                None,
                "not enough memory: the script reached its memory cap",
            ));
        }
        Ok(())
    }

    // ------------------------------------------------------------------ callbacks

    fn new_run(&mut self, code: usize, cb: Cb, ev: Option<i32>) -> Run {
        let id = self.next_cb;
        self.next_cb = self.next_cb.wrapping_add(1).max(1);
        if let Some(e) = ev.and_then(|e| self.events.get_mut(&e)) {
            e.runs += 1;
        }
        Run {
            code,
            pc: 0,
            stack: Vec::new(),
            ev,
            cb,
            id,
            waited: false,
            ui_id: 0,
            cc: -1,
        }
    }

    fn end_run(&mut self, run: &Run) {
        if let Some(e) = run.ev.and_then(|e| self.events.get_mut(&e)) {
            e.runs = e.runs.saturating_sub(1);
        }
    }

    /// Runs `run` until it ends or waits; parks it on a wait.
    fn drive(&mut self, mut run: Run, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        self.logged.clear();
        let r = self.exec(&mut run, ctx);
        match r {
            Ok(Flow::Done) => {
                self.end_run(&run);
                Ok(())
            }
            Ok(Flow::Wait(frames)) => {
                if self.parked.len() >= MAX_PARKED {
                    self.end_run(&run);
                    return Err(ScriptError::new(
                        None,
                        format!(
                            "more than {MAX_PARKED} callbacks are waiting at once; this one is stopped"
                        ),
                    ));
                }
                run.waited = true;
                let token = WAIT_TOKEN | self.next_token;
                self.next_token = (self.next_token + 1) & (WAIT_TOKEN - 1);
                ctx.set_timer(frames, token);
                self.parked.insert(token, run);
                Ok(())
            }
            Err(e) => {
                self.end_run(&run);
                Err(e)
            }
        }
    }

    fn run_cb(&mut self, cb: Cb, ev: Option<i32>, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        if let Some(&code) = self.prog.callbacks.get(&cb) {
            let run = self.new_run(code, cb, ev);
            self.drive(run, ctx)?;
        }
        Ok(())
    }

    /// `on init`, the restore of persistent values and controls, `on persistence_changed`
    /// (ksp.md §2.2, §4.2).
    pub fn init(&mut self, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        self.in_init = true;
        let r = self.run_cb(Cb::Init, None, ctx);
        self.in_init = false;
        if let Err(e) = r {
            // nothing is written back: the saved values were never restored
            self.persistent_dirty = false;
            self.restored = false;
            return Err(e);
        }
        self.restore_all(ctx);
        self.restored = true;
        self.bind_controls();
        // the snapshot after a load is what was saved (write-back compares before patching)
        self.persistent_dirty = true;
        self.run_cb(Cb::PersistenceChanged, None, ctx)?;
        self.mem_check()
    }

    fn restore_all(&mut self, ctx: &mut Ctx<'_>) {
        for d in self.persistent.clone() {
            self.restore(d, ctx);
        }
    }

    /// Sets declaration `d` from the saved values, if one has its name.
    fn restore(&mut self, d: usize, ctx: &mut Ctx<'_>) {
        let decl = self.prog.decls[d].clone();
        let Some(v) = self
            .saved
            .iter()
            .find(|(n, _)| *n == decl.name)
            .map(|x| x.1.clone())
        else {
            return;
        };
        let ok = match (&v, decl.ty, decl.len) {
            (PersistentValue::Int(i), Ty::Int, None) => {
                let mut i = (*i).clamp(i32::MIN as i64, i32::MAX as i64) as i32;
                if let VarKind::Widget(w) = decl.kind {
                    i = self.clamp_widget(w, i);
                }
                self.store.ints[decl.slot] = i;
                true
            }
            (PersistentValue::Real(r), Ty::Real, None) => {
                self.store.reals[decl.slot] = *r;
                true
            }
            (PersistentValue::Int(i), Ty::Real, None) => {
                self.store.reals[decl.slot] = *i as f64;
                true
            }
            (PersistentValue::Text(s), Ty::Str, None) => {
                self.store.strs[decl.slot] = s.chars().take(MAX_STRING).collect();
                true
            }
            (PersistentValue::List(items), t, Some(n)) => {
                for (i, it) in items.iter().take(n).enumerate() {
                    match (t, it) {
                        (Ty::Int, PersistentValue::Int(x)) => {
                            self.store.iarr[decl.slot][i] = *x as i32
                        }
                        (Ty::Real, PersistentValue::Real(x)) => self.store.rarr[decl.slot][i] = *x,
                        (Ty::Real, PersistentValue::Int(x)) => {
                            self.store.rarr[decl.slot][i] = *x as f64
                        }
                        (Ty::Str, PersistentValue::Text(x)) => {
                            let s: String = x.chars().take(MAX_STRING).collect();
                            self.mem += s.len() + 48;
                            self.store.sarr[decl.slot].insert(i as u32, s);
                        }
                        _ => {}
                    }
                }
                true
            }
            _ => false,
        };
        if !ok {
            ctx.log(
                LogLevel::Warning,
                Some(decl.line),
                format!(
                    "the saved value of {}{} does not fit its type; it keeps its value from on init",
                    decl.prefix, decl.name
                ),
            );
        }
    }

    /// Ties every widget to the instrument control of its name. A bound widget **is** its
    /// control: it takes the control's value (the model's on a load, the live one after a
    /// transport reset), clamped to its range, over what `on init` and the persistent
    /// restore left; nothing is moved. So a control keeps its value over a reopen, a
    /// re-apply and a rebuild, persistent or not, and the panel never disagrees with the
    /// sound. The saved values still restore unbound widgets and plain variables (M3b/T6
    /// settles T5's known gap; ksp.md Part 8).
    fn bind_controls(&mut self) {
        let prog = self.prog.clone();
        for (i, w) in prog.widgets.iter().enumerate() {
            let decl = &prog.decls[w.decl];
            let c = self
                .info
                .controls
                .iter()
                .find(|c| c.name == decl.name)
                .or_else(|| {
                    self.info
                        .controls
                        .iter()
                        .find(|c| c.name.eq_ignore_ascii_case(&decl.name))
                })
                .map(|c| (c.id, c.value));
            if let Some((id, value)) = c {
                self.widgets[i].control = Some(id);
                let v = self.controls.get(&id).copied().unwrap_or(value);
                if w.kind == WidgetKind::Label {
                    continue;
                }
                self.controls.insert(id, v);
                let x = self.clamp_widget(i, self.control_to_value(i, v));
                self.store.ints[decl.slot] = x;
            }
        }
    }

    /// A control value as the widget's variable value.
    fn control_to_value(&self, w: usize, v: f32) -> i32 {
        let kind = self.prog.widgets[w].kind;
        match kind {
            WidgetKind::Menu => {
                let idx = v.round().max(0.0) as usize;
                self.widgets[w].menu.get(idx).map_or(idx as i32, |m| m.1)
            }
            WidgetKind::Button | WidgetKind::Switch => (v.round() as i32).clamp(0, 1),
            _ => v.round() as i32,
        }
    }

    /// The widget's variable value as a control value.
    fn to_control(&self, w: usize, v: i32) -> f32 {
        match self.prog.widgets[w].kind {
            WidgetKind::Menu => self.widgets[w]
                .menu
                .iter()
                .position(|m| m.1 == v)
                .unwrap_or(0) as f32,
            _ => v as f32,
        }
    }

    fn clamp_widget(&self, w: usize, v: i32) -> i32 {
        let wd = &self.prog.widgets[w];
        match wd.kind {
            WidgetKind::Knob | WidgetKind::Slider => {
                let (lo, hi) = (
                    wd.params[0].min(wd.params[1]),
                    wd.params[0].max(wd.params[1]),
                );
                v.clamp(lo, hi)
            }
            WidgetKind::Button | WidgetKind::Switch => v.clamp(0, 1),
            _ => v,
        }
    }

    /// The widget's (min, max).
    fn widget_range(&self, w: usize) -> (i32, i32) {
        let wd = &self.prog.widgets[w];
        match wd.kind {
            WidgetKind::Knob | WidgetKind::Slider => (wd.params[0], wd.params[1]),
            WidgetKind::Button | WidgetKind::Switch => (0, 1),
            WidgetKind::Menu => {
                let m = &self.widgets[w].menu;
                (
                    m.iter().map(|x| x.1).min().unwrap_or(0),
                    m.iter().map(|x| x.1).max().unwrap_or(0),
                )
            }
            WidgetKind::Label => (0, 0),
        }
    }

    pub fn on_event(&mut self, event: &ScriptEvent, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        let mark = self.next_ev;
        let controls = self.controls.clone();
        let r = self.on_event_inner(event, ctx);
        // `note_off()` of incoming notes: their `on release` runs now, in this budget
        let mut r2 = Ok(());
        while r.is_ok() && r2.is_ok() && !self.releases.is_empty() {
            let e = self.releases.remove(0);
            if self.events.contains_key(&e) {
                r2 = self.run_cb(Cb::Release, Some(e), ctx);
                // its key-up already passed (an ignored release): the note is over now
                if self.events.get(&e).is_some_and(|x| x.key_released) {
                    self.release_event(e);
                }
            }
        }
        self.releases.clear();
        if r.is_err() || r2.is_err() {
            self.roll_back(event, mark, controls);
        }
        self.gc(ctx.now());
        r?;
        r2?;
        self.mem_check()
    }

    /// The host dropped what a failed callback did (its notes, changes and control moves):
    /// the event table and the controls follow. Variables keep what the callback wrote
    /// before it stopped (ksp.md Part 7).
    fn roll_back(&mut self, event: &ScriptEvent, mark: i32, controls: HashMap<u32, f32>) {
        let born: Vec<i32> = self
            .events
            .iter()
            .filter(|(k, e)| {
                let new = if self.next_ev >= mark {
                    **k >= mark && **k < self.next_ev
                } else {
                    **k >= mark || **k < self.next_ev
                };
                e.generated && new
            })
            .map(|(k, _)| *k)
            .collect();
        for k in born {
            if let Some(e) = self.events.remove(&k) {
                self.by_note.remove(&e.note);
            }
        }
        self.controls = controls;
        if let ScriptEvent::NoteOn { id, .. } = *event
            && let Some(&k) = self.by_note.get(&id)
            && let Some(e) = self.events.get_mut(&k)
        {
            // it plays unscripted
            e.key = e.orig_key;
            e.vel = e.orig_vel;
            e.groups = ALL_GROUPS;
            e.ignored = false;
            e.tune = 0;
            e.vol = 0;
            e.pan = 0;
            e.vol_zone = true;
            e.pan_zone = true;
            e.marks = 0;
            e.pars = [0; 4];
            e.poly.iter_mut().for_each(|p| *p = 0);
        }
    }

    fn on_event_inner(
        &mut self,
        event: &ScriptEvent,
        ctx: &mut Ctx<'_>,
    ) -> Result<(), ScriptError> {
        match *event {
            ScriptEvent::NoteOn {
                id,
                key,
                velocity,
                pan,
                tune,
            } => {
                let vel = (velocity * 127.0).round().clamp(1.0, 127.0) as u8;
                let e = self.new_event(id, key, vel, false, ctx.now(), None);
                if let Some(ev) = self.events.get_mut(&e) {
                    ev.orig_tune = tune;
                    ev.orig_pan = pan;
                }
                self.key_down[key as usize & 127] = true;
                self.key_start[key as usize & 127] = Some(ctx.now());
                self.run_cb(Cb::Note, Some(e), ctx)
            }
            ScriptEvent::NoteOff { id, key, velocity } => {
                self.key_down[key as usize & 127] = false;
                let Some(&e) = self.by_note.get(&id) else {
                    return Ok(());
                };
                let skip = match self.events.get_mut(&e) {
                    Some(ev) => {
                        ev.key_released = true;
                        ev.rel_vel = (velocity * 127.0).round().clamp(0.0, 127.0) as u8;
                        ev.script_released
                    }
                    None => true,
                };
                let r = if skip {
                    Ok(())
                } else {
                    self.run_cb(Cb::Release, Some(e), ctx)
                };
                // an ignored release: the note sounds on until a note_off()
                if let Some(ev) = self.events.get_mut(&e)
                    && ev.release_ignored
                {
                    ev.release_ignored = false;
                    return r;
                }
                self.release_event(e);
                if let Some(k) = self.events.get(&e).map(|v| v.orig_key) {
                    self.key_start[k as usize & 127] = None;
                }
                r
            }
            ScriptEvent::Controller { controller, value } => {
                let c = controller as usize;
                if c >= 130 {
                    return Ok(());
                }
                self.cc[c] = if controller == CONTROLLER_PITCH_BEND {
                    (value * 8192.0).round().clamp(-8192.0, 8191.0) as i32
                } else {
                    (value * 127.0).round().clamp(0.0, 127.0) as i32
                };
                self.touched = [false; 130];
                self.touched[c] = true;
                let r = match self.prog.callbacks.get(&Cb::Controller) {
                    Some(&code) => {
                        let mut run = self.new_run(code, Cb::Controller, None);
                        run.cc = controller as i32;
                        self.drive(run, ctx)
                    }
                    None => Ok(()),
                };
                self.touched[c] = false;
                r
            }
            ScriptEvent::Control { control, value } => {
                self.controls.insert(control, value);
                self.told.insert(control, value);
                let Some(w) = self.widgets.iter().position(|w| w.control == Some(control)) else {
                    return Ok(());
                };
                let decl = self.prog.widgets[w].decl;
                let slot = self.prog.decls[decl].slot;
                if self.prog.widgets[w].kind != WidgetKind::Label {
                    let x = self.control_to_value(w, value);
                    self.store.ints[slot] = x;
                    if self.persistent.contains(&decl) {
                        self.persistent_dirty = true;
                    }
                }
                let ui_id = names::FIRST_UI_ID + decl as i32;
                if let Some(&code) = self.prog.callbacks.get(&Cb::UiControls) {
                    let mut run = self.new_run(code, Cb::UiControls, None);
                    run.ui_id = ui_id;
                    self.drive(run, ctx)?;
                }
                if let Some(&code) = self.prog.ui_callbacks.get(&w) {
                    let mut run = self.new_run(code, Cb::UiControl, None);
                    run.ui_id = ui_id;
                    self.drive(run, ctx)?;
                }
                Ok(())
            }
            ScriptEvent::Timer { token } => match self.parked.remove(&token) {
                Some(run) => self.drive(run, ctx),
                None => Ok(()),
            },
        }
    }

    fn new_event(
        &mut self,
        note: NoteId,
        key: u8,
        vel: u8,
        generated: bool,
        now: SampleTime,
        parent: Option<i32>,
    ) -> i32 {
        if self.events.len() >= MAX_EVENTS {
            self.gc(now);
        }
        if self.events.len() >= MAX_EVENTS {
            // the oldest released event, else the oldest
            let k = self
                .events
                .iter()
                .find(|(_, e)| e.released && e.runs == 0)
                .map(|(k, _)| *k)
                .or_else(|| self.events.keys().next().copied());
            if let Some(k) = k
                && let Some(e) = self.events.remove(&k)
            {
                self.by_note.remove(&e.note);
            }
        }
        let id = self.next_ev;
        self.next_ev = if self.next_ev == i32::MAX {
            1
        } else {
            self.next_ev + 1
        };
        if let Some(old) = self.events.remove(&id) {
            self.by_note.remove(&old.note);
        }
        self.events.insert(
            id,
            Ev {
                note,
                key,
                orig_key: key,
                vel,
                orig_vel: vel,
                rel_vel: 0,
                tune: 0,
                vol: 0,
                pan: 0,
                vol_zone: true,
                pan_zone: true,
                pars: [0; 4],
                marks: 0,
                poly: vec![0; self.prog.n_poly],
                generated,
                released: false,
                script_released: false,
                ignored: false,
                release_ignored: false,
                key_released: false,
                runs: 0,
                start: now,
                orig_tune: 0.0,
                orig_pan: 0.0,
                expires: None,
                parent,
                groups: ALL_GROUPS,
            },
        );
        self.by_note.insert(note, id);
        id
    }

    /// The event's note ended: it and the notes it started with duration -1.
    fn release_event(&mut self, e: i32) {
        if let Some(ev) = self.events.get_mut(&e) {
            ev.released = true;
        }
        for ev in self.events.values_mut() {
            if ev.parent == Some(e) {
                ev.released = true;
            }
        }
    }

    /// Forgets events whose note ended and whose callbacks all ended (ksp.md §3.5).
    fn gc(&mut self, now: SampleTime) {
        let dead: Vec<i32> = self
            .events
            .iter()
            .filter(|(_, e)| e.runs == 0 && (e.released || e.expires.is_some_and(|x| now >= x)))
            .map(|(k, _)| *k)
            .collect();
        for k in dead {
            if let Some(e) = self.events.remove(&k) {
                self.by_note.remove(&e.note);
            }
        }
    }

    /// On init finished and the saved values were restored.
    pub fn restored(&self) -> bool {
        self.restored
    }

    pub fn reset_parked(&mut self) {
        self.parked.clear();
    }

    // ------------------------------------------------------------------ persistence

    /// The persistent values when they changed since the last call.
    pub fn take_persistent(&mut self) -> Option<Vec<(String, PersistentValue)>> {
        if !self.persistent_dirty || !self.restored {
            return None;
        }
        self.persistent_dirty = false;
        Some(self.persistent_values())
    }

    fn persistent_cells(&self) -> usize {
        self.persistent
            .iter()
            .map(|&d| self.prog.decls[d].len.unwrap_or(1))
            .sum()
    }

    pub fn persistent_values(&self) -> Vec<(String, PersistentValue)> {
        let mut out = Vec::new();
        for &d in &self.persistent {
            let decl = &self.prog.decls[d];
            let v = match (decl.ty, decl.len) {
                (Ty::Int, None) => PersistentValue::Int(self.store.ints[decl.slot] as i64),
                (Ty::Real, None) => PersistentValue::Real(self.store.reals[decl.slot]),
                (Ty::Str, None) => PersistentValue::Text(self.store.strs[decl.slot].clone()),
                (Ty::Int, Some(_)) => PersistentValue::List(
                    self.store.iarr[decl.slot]
                        .iter()
                        .map(|x| PersistentValue::Int(*x as i64))
                        .collect(),
                ),
                (Ty::Real, Some(_)) => PersistentValue::List(
                    self.store.rarr[decl.slot]
                        .iter()
                        .map(|x| PersistentValue::Real(*x))
                        .collect(),
                ),
                (_, Some(n)) => PersistentValue::List(
                    (0..n as u32)
                        .map(|i| {
                            PersistentValue::Text(
                                self.store.sarr[decl.slot]
                                    .get(&i)
                                    .cloned()
                                    .unwrap_or_default(),
                            )
                        })
                        .collect(),
                ),
                _ => continue,
            };
            out.push((decl.name.clone(), v));
        }
        out
    }

    // ------------------------------------------------------------------ the seam for T6

    pub fn widgets(&self) -> Vec<Widget> {
        self.prog
            .widgets
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let d = &self.prog.decls[w.decl];
                let s = &self.widgets[i];
                let (min, max) = self.widget_range(i);
                Widget {
                    name: d.name.clone(),
                    kind: w.kind.name(),
                    min,
                    max,
                    ratio: if w.kind == WidgetKind::Knob {
                        w.params[2]
                    } else {
                        1
                    },
                    size: if w.kind == WidgetKind::Label {
                        Some((w.params[0], w.params[1]))
                    } else {
                        None
                    },
                    value: self.store.ints[d.slot],
                    default: s.default,
                    menu: s.menu.clone(),
                    label: s.label.clone(),
                    text: s.text.clone(),
                    unit: s.unit,
                    help: s.help.clone(),
                    short_name: s.short_name.clone(),
                    automation_name: s.automation_name.clone(),
                    automatable: w.kind != WidgetKind::Button && s.allow_automation != 0,
                    automation_id: s.automation_id,
                    hidden: s.hide != 0,
                    persistent: self.persistent.contains(&w.decl),
                    control: s.control,
                    position: s.pos_set.then_some(s.pos),
                    line: d.line,
                }
            })
            .collect()
    }

    // ------------------------------------------------------------------ the interpreter

    fn exec(&mut self, run: &mut Run, ctx: &mut Ctx<'_>) -> Result<Flow, ScriptError> {
        let prog = self.prog.clone();
        loop {
            let code: &Vec<Line> = &prog.codes[run.code];
            if run.pc >= code.len() {
                match run.stack.pop() {
                    Some((c, pc)) => {
                        run.code = c;
                        run.pc = pc;
                        continue;
                    }
                    None => return Ok(Flow::Done),
                }
            }
            ctx.charge(1).map_err(|_| ScriptError::overrun())?;
            let l = &code[run.pc];
            let line = l.line;
            run.pc += 1;
            match &l.op {
                Op::Assign(lv, e) => {
                    let v = self.eval(e, run, ctx)?;
                    self.assign(lv, v, run, ctx, line)?;
                }
                Op::Exec(f, args) => {
                    self.call(*f, args, run, ctx, line)?;
                }
                Op::Unsupported(u) => {
                    let name = prog.unsupported[*u].0.clone();
                    self.unsupported(ctx, &name, line);
                }
                Op::Init(d, vals) => self.init_decl(*d, vals, run, ctx, line)?,
                Op::Jump(t) => run.pc = *t,
                Op::JumpIfNot(c, t) => {
                    if !self.eval(c, run, ctx)?.truth() {
                        run.pc = *t;
                    }
                }
                Op::Select(e, table, end) => {
                    let v = self.eval(e, run, ctx)?.int();
                    run.pc = table
                        .iter()
                        .find(|(lo, hi, _)| *lo <= v && v <= *hi)
                        .map_or(*end, |c| c.2);
                }
                Op::Call(f) => {
                    if run.stack.len() >= MAX_CALL_DEPTH {
                        return Err(ScriptError::new(
                            Some(line),
                            "functions call each other too deep",
                        ));
                    }
                    run.stack.push((run.code, run.pc));
                    run.code = *f;
                    run.pc = 0;
                }
                Op::Exit => match run.stack.pop() {
                    Some((c, pc)) => {
                        run.code = c;
                        run.pc = pc;
                    }
                    None => return Ok(Flow::Done),
                },
                Op::Wait(e) => {
                    let us = self.eval(e, run, ctx)?.int();
                    if us < 0 {
                        self.warn(
                            ctx,
                            line,
                            "wait<0",
                            format!("wait({us}): a negative time does not pause"),
                        );
                    }
                    if us <= 0 {
                        continue;
                    }
                    if matches!(run.cb, Cb::Init | Cb::PersistenceChanged) {
                        self.warn(
                            ctx,
                            line,
                            "wait-init",
                            format!(
                                "wait() does not pause on {}; the callback carries on",
                                run.cb.name()
                            ),
                        );
                        continue;
                    }
                    return Ok(Flow::Wait(us_to_frames(us as i64, ctx.sample_rate())));
                }
            }
        }
    }

    fn init_decl(
        &mut self,
        d: usize,
        vals: &[E],
        run: &mut Run,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) -> Result<(), ScriptError> {
        let decl = self.prog.decls[d].clone();
        let mut vs = Vec::with_capacity(vals.len());
        for e in vals {
            vs.push(self.eval(e, run, ctx)?);
        }
        match decl.len {
            None => {
                let v = vs.pop().unwrap_or(V::I(0));
                let lv = match (decl.ty, &decl.kind) {
                    (_, VarKind::Poly(p)) => LV::Poly(*p),
                    (Ty::Int, _) => LV::Int(decl.slot),
                    (Ty::Real, _) => LV::Real(decl.slot),
                    _ => LV::Str(decl.slot),
                };
                self.assign(&lv, v, run, ctx, line)?;
            }
            Some(n) => {
                // filling is work too: one point per 16 cells
                ctx.charge(n as u64 / 16)
                    .map_err(|_| ScriptError::overrun())?;
                // a shorter list fills the rest with its last value (ksp.md §1.2)
                let last = vs.last().cloned().unwrap_or(V::I(0));
                for i in 0..n {
                    let v = vs.get(i).cloned().unwrap_or_else(|| last.clone());
                    match decl.ty {
                        Ty::Int => self.store.iarr[decl.slot][i] = v.int(),
                        Ty::Real => self.store.rarr[decl.slot][i] = v.real(),
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    fn index(&mut self, i: i32, len: usize, ctx: &mut Ctx<'_>, line: u32) -> Option<usize> {
        if i >= 0 && (i as usize) < len {
            Some(i as usize)
        } else {
            self.error(
                ctx,
                line,
                "index",
                format!("array index {i} is outside 0..{}", len as i64 - 1),
            );
            None
        }
    }

    fn assign(
        &mut self,
        lv: &LV,
        v: V,
        run: &mut Run,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) -> Result<(), ScriptError> {
        match lv {
            LV::Int(s) => {
                self.store.ints[*s] = v.int();
                if let Some(&w) = self.widget_of.get(s) {
                    self.widget_moved(w, ctx);
                }
                self.dirty(Ty::Int, false, *s);
            }
            LV::Real(s) => {
                self.store.reals[*s] = v.real();
                self.dirty(Ty::Real, false, *s);
            }
            LV::Str(s) => {
                let t = self.limit(v.text(), ctx, line);
                let old = self.store.strs[*s].len();
                self.mem = self.mem.saturating_sub(old) + t.len();
                self.store.strs[*s] = t;
                self.dirty(Ty::Str, false, *s);
                self.mem_check()?;
            }
            LV::Poly(p) => match run.ev.and_then(|e| self.events.get_mut(&e)) {
                Some(ev) => ev.poly[*p] = v.int(),
                None => self.error(
                    ctx,
                    line,
                    "poly",
                    "a polyphonic variable has no event here; nothing is stored",
                ),
            },
            LV::IElem(s, i) => {
                let i = self.eval(i, run, ctx)?.int();
                let n = self.store.iarr[*s].len();
                if let Some(i) = self.index(i, n, ctx, line) {
                    self.store.iarr[*s][i] = v.int();
                    self.dirty(Ty::Int, true, *s);
                }
            }
            LV::RElem(s, i) => {
                let i = self.eval(i, run, ctx)?.int();
                let n = self.store.rarr[*s].len();
                if let Some(i) = self.index(i, n, ctx, line) {
                    self.store.rarr[*s][i] = v.real();
                    self.dirty(Ty::Real, true, *s);
                }
            }
            LV::SElem(s, i) => {
                let i = self.eval(i, run, ctx)?.int();
                let n = self.prog.sarr[*s];
                if let Some(i) = self.index(i, n, ctx, line) {
                    let t = self.limit(v.text(), ctx, line);
                    let old = self.store.sarr[*s]
                        .get(&(i as u32))
                        .map_or(0, |x| x.len() + 48);
                    self.mem = self.mem.saturating_sub(old) + t.len() + 48;
                    self.store.sarr[*s].insert(i as u32, t);
                    self.dirty(Ty::Str, true, *s);
                    self.mem_check()?;
                }
            }
        }
        Ok(())
    }

    fn limit(&mut self, s: String, ctx: &mut Ctx<'_>, line: u32) -> String {
        if s.chars().count() > MAX_STRING {
            self.warn(
                ctx,
                line,
                "long",
                format!("a string longer than {MAX_STRING} characters is cut to {MAX_STRING}"),
            );
            s.chars().take(MAX_STRING).collect()
        } else {
            s
        }
    }

    fn dirty(&mut self, ty: Ty, array: bool, slot: usize) {
        if self.persistent_dirty || self.persistent.is_empty() {
            return;
        }
        let prog = self.prog.clone();
        if self.persistent.iter().any(|&d| {
            let x = &prog.decls[d];
            x.ty == ty && x.len.is_some() == array && x.slot == slot
        }) {
            self.persistent_dirty = true;
        }
    }

    /// The script moved widget `w` (an assignment or `$CONTROL_PAR_VALUE`): after on init,
    /// its control follows (the script is not called back).
    fn widget_moved(&mut self, w: usize, ctx: &mut Ctx<'_>) {
        if self.in_init {
            return;
        }
        if let Some(c) = self.widgets[w].control {
            let slot = self.prog.decls[self.prog.widgets[w].decl].slot;
            let v = self.to_control(w, self.store.ints[slot]);
            self.controls.insert(c, v);
            ctx.set_control(c, v);
        }
    }

    // ------------------------------------------------------------------ expressions

    fn ev(&self, run: &Run) -> Option<&Ev> {
        run.ev.and_then(|e| self.events.get(&e))
    }

    fn eval(&mut self, e: &E, run: &mut Run, ctx: &mut Ctx<'_>) -> Result<V, ScriptError> {
        Ok(match e {
            E::I(v) => V::I(*v),
            E::R(v) => V::R(*v),
            E::S(s) => V::S(s.clone()),
            E::Int(s) => V::I(self.store.ints[*s]),
            E::Real(s) => V::R(self.store.reals[*s]),
            E::Str(s) => V::S(self.store.strs[*s].clone()),
            E::Poly(p, line) => match self.ev(run) {
                Some(ev) => V::I(ev.poly[*p]),
                None => {
                    self.error(
                        ctx,
                        *line,
                        "poly",
                        "a polyphonic variable has no event here; it reads 0",
                    );
                    V::I(0)
                }
            },
            E::IElem(s, i, line) => {
                let i = self.eval(i, run, ctx)?.int();
                let n = self.store.iarr[*s].len();
                V::I(
                    self.index(i, n, ctx, *line)
                        .map_or(0, |i| self.store.iarr[*s][i]),
                )
            }
            E::RElem(s, i, line) => {
                let i = self.eval(i, run, ctx)?.int();
                let n = self.store.rarr[*s].len();
                V::R(
                    self.index(i, n, ctx, *line)
                        .map_or(0.0, |i| self.store.rarr[*s][i]),
                )
            }
            E::SElem(s, i, line) => {
                let i = self.eval(i, run, ctx)?.int();
                let n = self.prog.sarr[*s];
                V::S(
                    self.index(i, n, ctx, *line)
                        .and_then(|i| self.store.sarr[*s].get(&(i as u32)).cloned())
                        .unwrap_or_default(),
                )
            }
            E::BVar(b, _) => V::I(self.bvar(*b, run, ctx)),
            E::BElem(a, i, line) => {
                let i = self.eval(i, run, ctx)?.int();
                match self.index(i, a.cells(), ctx, *line) {
                    None => V::I(0),
                    Some(i) => V::I(match a {
                        BArr::Cc => self.cc[i],
                        BArr::CcTouched => self.touched[i] as i32,
                        BArr::KeyDown => self.key_down[i] as i32,
                        BArr::NoteDuration => self.key_start[i].map_or(0, |s| {
                            frames_to_us(ctx.now().saturating_sub(s), ctx.sample_rate()) as i32
                        }),
                        BArr::EventPar => self.ev(run).map_or(0, |e| e.pars[i]),
                    }),
                }
            }
            E::Un(u, x, _) => {
                let x = self.eval(x, run, ctx)?;
                match u {
                    Un::INeg => V::I(x.int().wrapping_neg()),
                    Un::RNeg => V::R(-x.real()),
                    Un::BitNot => V::I(!x.int()),
                    Un::Not => V::B(!x.truth()),
                }
            }
            E::Bin(b, l, r, line) => {
                // `and` / `or` evaluate both sides (KSP has no side effects to skip)
                let a = self.eval(l, run, ctx)?;
                let c = self.eval(r, run, ctx)?;
                self.binary(*b, a, c, ctx, *line)
            }
            E::Call(f, args, line) => self.call(*f, args, run, ctx, *line)?,
            E::Unsupported(u, ty, line) => {
                let name = self.prog.unsupported[*u].0.clone();
                self.unsupported(ctx, &name, *line);
                match ty {
                    Ty::Real => V::R(0.0),
                    Ty::Str => V::S(String::new()),
                    _ => V::I(0),
                }
            }
        })
    }

    fn binary(&mut self, b: Bin, a: V, c: V, ctx: &mut Ctx<'_>, line: u32) -> V {
        use BinOp::*;
        match b {
            Bin::Concat => {
                let mut s = a.text();
                s.push_str(&c.text());
                V::S(s)
            }
            Bin::And => V::B(a.truth() && c.truth()),
            Bin::Or => V::B(a.truth() || c.truth()),
            Bin::Xor => V::B(a.truth() != c.truth()),
            Bin::I(op) => {
                let (x, y) = (a.int(), c.int());
                match op {
                    Add => V::I(x.wrapping_add(y)),
                    Sub => V::I(x.wrapping_sub(y)),
                    Mul => V::I(x.wrapping_mul(y)),
                    Div | Mod if y == 0 => {
                        self.error(ctx, line, "div0", "division by zero; the result is 0");
                        V::I(0)
                    }
                    Div => V::I(x.wrapping_div(y)),
                    Mod => V::I(x.wrapping_rem(y)),
                    BitAnd => V::I(x & y),
                    BitOr => V::I(x | y),
                    BitXor => V::I(x ^ y),
                    Eq => V::B(x == y),
                    Ne => V::B(x != y),
                    Lt => V::B(x < y),
                    Gt => V::B(x > y),
                    Le => V::B(x <= y),
                    Ge => V::B(x >= y),
                    _ => V::I(0),
                }
            }
            Bin::R(op) => {
                let (x, y) = (a.real(), c.real());
                match op {
                    Add => V::R(x + y),
                    Sub => V::R(x - y),
                    Mul => V::R(x * y),
                    Div => V::R(x / y),
                    Mod => V::R(x % y),
                    Eq => V::B(x == y),
                    Ne => V::B(x != y),
                    Lt => V::B(x < y),
                    Gt => V::B(x > y),
                    Le => V::B(x <= y),
                    Ge => V::B(x >= y),
                    _ => V::R(0.0),
                }
            }
            Bin::S(op) => {
                let eq = a == c;
                V::B(if op == Eq { eq } else { !eq })
            }
        }
    }

    fn bvar(&mut self, b: BVar, run: &Run, ctx: &mut Ctx<'_>) -> i32 {
        let sr = ctx.sample_rate();
        match b {
            BVar::EventId => run.ev.filter(|e| self.events.contains_key(e)).unwrap_or(0),
            BVar::EventNote => self.ev(run).map_or(0, |e| e.key as i32),
            BVar::EventVelocity => self.ev(run).map_or(0, |e| e.vel as i32),
            BVar::CcNum => run.cc,
            BVar::NoteHeld => self
                .ev(run)
                .map_or(0, |e| self.key_down[e.orig_key as usize & 127] as i32),
            BVar::EngineUptime => (ctx.now() as f64 * 1000.0 / sr.max(1.0)) as i64 as i32,
            BVar::KspTimer => frames_to_us(ctx.now().saturating_sub(self.timer_base), sr) as i32,
            BVar::CallbackId => run.id,
            BVar::UiId => run.ui_id,
            BVar::NumGroups => self.info.groups.len() as i32,
        }
    }

    // ------------------------------------------------------------------ commands

    fn arg(&mut self, a: &Arg, run: &mut Run, ctx: &mut Ctx<'_>) -> Result<V, ScriptError> {
        match a {
            Arg::E(e) => self.eval(e, run, ctx),
            _ => Ok(V::I(0)),
        }
    }

    fn var_of(a: &Arg) -> usize {
        match a {
            Arg::Var(d) => *d,
            _ => 0,
        }
    }

    fn widget_of_decl(&self, d: usize) -> Option<usize> {
        match self.prog.decls[d].kind {
            VarKind::Widget(w) => Some(w),
            _ => None,
        }
    }

    /// The events an id names: one event, `$ALL_EVENTS` or `by_marks(…)`.
    fn targets(&mut self, id: i32, ctx: &mut Ctx<'_>, line: u32, what: &str) -> Vec<i32> {
        if id == names::ALL_EVENTS {
            return self
                .events
                .iter()
                .filter(|(_, e)| !e.released && !e.ignored)
                .map(|(k, _)| *k)
                .collect();
        }
        if id < 0 && id & !names::MARK_BITS == names::BY_MARKS {
            let mask = id & names::MARK_BITS;
            return self
                .events
                .iter()
                .filter(|(_, e)| !e.released && !e.ignored && e.marks & mask != 0)
                .map(|(k, _)| *k)
                .collect();
        }
        if self.events.contains_key(&id) {
            return vec![id];
        }
        self.warn(
            ctx,
            line,
            what,
            format!("{what}: no event has id {id}; nothing changes"),
        );
        Vec::new()
    }

    fn one_target(&mut self, id: i32, ctx: &mut Ctx<'_>, line: u32, what: &str) -> Option<i32> {
        if id == names::ALL_EVENTS || (id < 0 && id & !names::MARK_BITS == names::BY_MARKS) {
            self.error(
                ctx,
                line,
                what,
                format!("{what} takes one event id, not $ALL_EVENTS or by_marks()"),
            );
            return None;
        }
        self.targets(id, ctx, line, what).into_iter().next()
    }

    fn allowed(&mut self, run: &Run, ctx: &mut Ctx<'_>, line: u32, name: &str, cbs: &[Cb]) -> bool {
        if cbs.contains(&run.cb) {
            true
        } else {
            self.warn(
                ctx,
                line,
                name,
                format!(
                    "{name} is not allowed in on {}; nothing happens",
                    run.cb.name()
                ),
            );
            false
        }
    }

    /// The zone a note plays (the first whose keys and velocities cover it in an allowed
    /// group): its volume and pan, for the zone flags of ksp.md §3.4.
    fn zone_of(&self, e: &Ev) -> (f32, f32) {
        self.info
            .zones
            .iter()
            .find(|z| {
                (z.keys.0..=z.keys.1).contains(&e.key)
                    && (z.velocity.0..=z.velocity.1).contains(&e.vel)
                    && (z.group >= 64 || e.groups & (1 << z.group) != 0)
            })
            .map_or((0.0, 0.0), |z| (z.volume_db, z.pan))
    }

    fn send_tune(&self, e: &Ev, ctx: &mut Ctx<'_>) {
        let st = e.tune as f32 / 100_000.0 + e.orig_tune;
        ctx.change_tune(e.note, st, false);
    }

    fn send_vol(&self, e: &Ev, ctx: &mut Ctx<'_>) {
        let (zdb, _) = self.zone_of(e);
        let db = e.vol as f32 / 1000.0 - if e.vol_zone { 0.0 } else { zdb };
        ctx.change_volume(e.note, db, false);
    }

    fn send_pan(&self, e: &Ev, ctx: &mut Ctx<'_>) {
        let (_, zpan) = self.zone_of(e);
        let p = e.pan as f32 / 1000.0 - if e.pan_zone { 0.0 } else { zpan } + e.orig_pan;
        ctx.change_pan(e.note, p, false);
    }

    fn change(&mut self, which: u8, id: i32, amount: i32, mode: i32, ctx: &mut Ctx<'_>, line: u32) {
        let name = ["change_tune", "change_vol", "change_pan"][which as usize];
        let max_mode = if which == 0 { 1 } else { 2 };
        if !(0..=max_mode).contains(&mode) {
            self.error(
                ctx,
                line,
                name,
                format!("{name}: mode {mode} is not 0..{max_mode}; nothing changes"),
            );
            return;
        }
        for k in self.targets(id, ctx, line, name) {
            let Some(e) = self.events.get_mut(&k) else {
                continue;
            };
            let (val, flag) = match which {
                0 => (&mut e.tune, None),
                1 => (&mut e.vol, Some(&mut e.vol_zone)),
                _ => (&mut e.pan, Some(&mut e.pan_zone)),
            };
            match mode {
                0 => {
                    *val = amount;
                    if let Some(f) = flag {
                        *f = false;
                    }
                }
                1 => *val = val.wrapping_add(amount),
                _ => {
                    *val = amount;
                    if let Some(f) = flag {
                        *f = true;
                    }
                }
            }
            if which == 2 {
                e.pan = e.pan.clamp(-1000, 1000);
            }
            let e = e.clone();
            match which {
                0 => self.send_tune(&e, ctx),
                1 => self.send_vol(&e, ctx),
                _ => self.send_pan(&e, ctx),
            }
        }
    }

    fn call(
        &mut self,
        f: Fn,
        args: &[Arg],
        run: &mut Run,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) -> Result<V, ScriptError> {
        // evaluated arguments (variables and lvalues stay as they are)
        let mut v = Vec::with_capacity(args.len());
        for a in args {
            v.push(self.arg(a, run, ctx)?);
        }
        let i = |k: usize| v.get(k).map_or(0, |x| x.int());
        let r = |k: usize| v.get(k).map_or(0.0, |x| x.real());
        let s = |k: usize| match v.get(k) {
            Some(V::S(x)) => x.clone(),
            _ => String::new(),
        };
        Ok(match f {
            Fn::Message => {
                let t = v.first().cloned().unwrap_or(V::I(0)).text();
                ctx.log(LogLevel::Info, Some(line), t);
                V::I(0)
            }
            Fn::Inc | Fn::Dec => {
                if let Some(Arg::L(lv)) = args.first() {
                    let cur = self.read_lv(lv, run, ctx, line)?;
                    let n = if f == Fn::Inc {
                        cur.wrapping_add(1)
                    } else {
                        cur.wrapping_sub(1)
                    };
                    self.assign(lv, V::I(n), run, ctx, line)?;
                }
                V::I(0)
            }
            Fn::Abs => match &v[0] {
                V::R(x) => V::R(x.abs()),
                x => V::I(x.int().wrapping_abs()),
            },
            Fn::Signbit => V::I(match &v[0] {
                V::R(x) => x.is_sign_negative() as i32,
                x => (x.int() < 0) as i32,
            }),
            Fn::Sgn => V::I(match &v[0] {
                V::R(x) => {
                    if *x > 0.0 {
                        1
                    } else if *x < 0.0 {
                        -1
                    } else {
                        0
                    }
                }
                x => x.int().signum(),
            }),
            Fn::ShLeft => V::I(i(0).wrapping_shl(i(1).rem_euclid(32) as u32)),
            Fn::ShRight => V::I(i(0).wrapping_shr(i(1).rem_euclid(32) as u32)),
            Fn::Random => {
                let (lo, hi) = (i(0).min(i(1)), i(0).max(i(1)));
                V::I(ctx.random_range(lo as i64, hi as i64) as i32)
            }
            Fn::Msb => V::I((i(0) >> 7) & 127),
            Fn::Lsb => V::I(i(0) & 127),
            Fn::Exp => V::R(r(0).exp()),
            Fn::Exp2 => V::R(r(0).exp2()),
            Fn::Log => V::R(r(0).ln()),
            Fn::Log2 => V::R(r(0).log2()),
            Fn::Log10 => V::R(r(0).log10()),
            Fn::Pow => V::R(r(0).powf(r(1))),
            Fn::Sqrt => V::R(r(0).sqrt()),
            Fn::Cbrt => V::R(r(0).cbrt()),
            Fn::Ceil => V::R(r(0).ceil()),
            Fn::Floor => V::R(r(0).floor()),
            Fn::Round => V::R(r(0).round()),
            Fn::Cos => V::R(r(0).cos()),
            Fn::Sin => V::R(r(0).sin()),
            Fn::Tan => V::R(r(0).tan()),
            Fn::Acos => V::R(r(0).acos()),
            Fn::Asin => V::R(r(0).asin()),
            Fn::Atan => V::R(r(0).atan()),
            Fn::Real => V::R(i(0) as f64),
            Fn::IntToReal => {
                self.once(
                    ctx,
                    line,
                    "int_to_real",
                    "int_to_real() is deprecated (Kontakt 7.1); it works as real()".into(),
                );
                V::R(i(0) as f64)
            }
            Fn::Int | Fn::RealToInt => {
                if f == Fn::RealToInt {
                    self.once(
                        ctx,
                        line,
                        "real_to_int",
                        "real_to_int() is deprecated (Kontakt 7.1); it works as int()".into(),
                    );
                }
                let x = r(0);
                let t = x.trunc();
                if !(i32::MIN as f64..=i32::MAX as f64).contains(&t) {
                    self.warn(
                        ctx,
                        line,
                        "int",
                        format!(
                            "int({}) is outside the 32-bit range; the value wraps",
                            fmt_real(x)
                        ),
                    );
                    let w = if t.is_finite() {
                        t.rem_euclid(4_294_967_296.0)
                    } else {
                        0.0
                    };
                    V::I(w as u32 as i32)
                } else {
                    V::I(t as i32)
                }
            }
            Fn::InRange => V::B(match (&v[0], &v[1], &v[2]) {
                (V::R(x), V::R(lo), V::R(hi)) => lo <= x && x <= hi,
                _ => i(1) <= i(0) && i(0) <= i(2),
            }),
            Fn::PlayNote => V::I(self.play_note(i(0), i(1), i(2), i(3), run, ctx, line)),
            Fn::IgnoreEvent => {
                if self.allowed(run, ctx, line, "ignore_event", &[Cb::Note, Cb::Release]) {
                    self.ignore_event(i(0), run, ctx, line);
                }
                V::I(0)
            }
            Fn::NoteOff => {
                if v.len() > 1 && i(1) != 0 {
                    self.once(
                        ctx,
                        line,
                        "note_off_offset",
                        "note_off()'s offset is not supported; the note is released at once".into(),
                    );
                }
                for k in self.targets(i(0), ctx, line, "note_off") {
                    let Some(e) = self.events.get(&k).cloned() else {
                        continue;
                    };
                    if e.released || e.script_released {
                        continue;
                    }
                    ctx.release_note(e.note);
                    if e.generated {
                        self.release_event(k);
                    } else {
                        if let Some(x) = self.events.get_mut(&k) {
                            x.script_released = true;
                        }
                        self.releases.push(k);
                    }
                }
                V::I(0)
            }
            Fn::ChangeTune => {
                self.change(0, i(0), i(1), i(2), ctx, line);
                V::I(0)
            }
            Fn::ChangeVol => {
                self.change(1, i(0), i(1), i(2), ctx, line);
                V::I(0)
            }
            Fn::ChangePan => {
                self.change(2, i(0), i(1), i(2), ctx, line);
                V::I(0)
            }
            Fn::ChangeVelo | Fn::ChangeNote => {
                let name = if f == Fn::ChangeVelo {
                    "change_velo"
                } else {
                    "change_note"
                };
                if self.allowed(run, ctx, line, name, &[Cb::Note])
                    && let Some(k) = self.one_target(i(0), ctx, line, name)
                {
                    self.change_key_or_velo(f == Fn::ChangeNote, k, i(1), run, ctx, line);
                }
                V::I(0)
            }
            Fn::SetEventPar => {
                self.set_event_par(i(0), i(1), i(2), run, ctx, line);
                V::I(0)
            }
            Fn::GetEventPar => V::I(self.get_event_par(i(0), i(1), ctx, line)),
            Fn::SetEventMark | Fn::DeleteEventMark => {
                let name = if f == Fn::SetEventMark {
                    "set_event_mark"
                } else {
                    "delete_event_mark"
                };
                let mask = i(1) & names::MARK_BITS;
                for k in self.targets(i(0), ctx, line, name) {
                    if let Some(e) = self.events.get_mut(&k) {
                        if f == Fn::SetEventMark {
                            e.marks |= mask;
                        } else {
                            e.marks &= !mask;
                        }
                    }
                }
                V::I(0)
            }
            Fn::ByMarks => V::I(names::BY_MARKS | (i(0) & names::MARK_BITS)),
            Fn::AllowGroup | Fn::DisallowGroup => {
                let name = if f == Fn::AllowGroup {
                    "allow_group"
                } else {
                    "disallow_group"
                };
                if self.allowed(run, ctx, line, name, &[Cb::Note, Cb::Release]) {
                    self.group_mask(f == Fn::AllowGroup, i(0), run, ctx, line);
                }
                V::I(0)
            }
            Fn::GetGroupIdx => V::I(
                self.info
                    .groups
                    .iter()
                    .position(|g| g.name == s(0))
                    .map_or(names::NI_NOT_FOUND, |p| p as i32),
            ),
            Fn::FindGroup => {
                self.once(
                    ctx,
                    line,
                    "find_group",
                    "find_group() is deprecated (Kontakt 7.1): it returns 0 when no group has the name; use get_group_idx()".into(),
                );
                V::I(
                    self.info
                        .groups
                        .iter()
                        .position(|g| g.name == s(0))
                        .map_or(0, |p| p as i32),
                )
            }
            Fn::Wait => V::I(0),
            Fn::ResetKspTimer => {
                self.timer_base = ctx.now();
                V::I(0)
            }
            Fn::AddMenuItem => {
                if run.cb != Cb::Init {
                    self.warn(
                        ctx,
                        line,
                        "add_menu_item",
                        "add_menu_item works only in on init; nothing is added",
                    );
                } else if let Some(w) = self.widget_of_decl(Self::var_of(&args[0])) {
                    if self.prog.widgets[w].kind != WidgetKind::Menu {
                        self.error(ctx, line, "add_menu_item", "add_menu_item takes a ui_menu");
                    } else if self.widgets[w].menu.len() >= MAX_MENU_ITEMS {
                        self.error(
                            ctx,
                            line,
                            "add_menu_item",
                            format!("a menu holds at most {MAX_MENU_ITEMS} items"),
                        );
                    } else {
                        let text = self.limit(s(1), ctx, line);
                        self.mem += text.len() + 32;
                        self.widgets[w].menu.push((text, i(2)));
                        self.mem_check()?;
                    }
                }
                V::I(0)
            }
            Fn::GetUiId => V::I(names::FIRST_UI_ID + Self::var_of(&args[0]) as i32),
            Fn::SetControlPar | Fn::SetControlParStr => {
                let val = if f == Fn::SetControlPar {
                    V::I(i(2))
                } else {
                    V::S(s(2))
                };
                self.set_control_par(i(0), i(1), val, run, ctx, line)?;
                V::I(0)
            }
            Fn::GetControlPar => V::I(self.get_control_par(i(0), i(1), ctx, line)),
            Fn::GetControlParStr => V::S(self.get_control_par_str(i(0), i(1), ctx, line)),
            Fn::SetKnobDefval | Fn::SetKnobLabel | Fn::SetKnobUnit | Fn::SetText => {
                if let Some(w) = self.widget_of_decl(Self::var_of(&args[0])) {
                    match f {
                        Fn::SetKnobDefval => self.widgets[w].default = i(1),
                        Fn::SetKnobUnit => self.widgets[w].unit = i(1),
                        Fn::SetKnobLabel => {
                            let t = self.limit(s(1), ctx, line);
                            self.widgets[w].label = t;
                        }
                        _ => {
                            let t = self.limit(s(1), ctx, line);
                            self.widgets[w].text = t;
                        }
                    }
                }
                V::I(0)
            }
            Fn::MakePersistent | Fn::MakeInstrPersistent | Fn::ReadPersistentVar => {
                let d = Self::var_of(&args[0]);
                if matches!(self.prog.decls[d].kind, VarKind::Poly(_) | VarKind::Const) {
                    self.error(
                        ctx,
                        line,
                        "persist",
                        "constants and polyphonic variables cannot be persistent",
                    );
                } else if f == Fn::ReadPersistentVar {
                    self.restore(d, ctx);
                } else if !self.persistent.contains(&d)
                    && self.persistent_cells() + self.prog.decls[d].len.unwrap_or(1)
                        > MAX_PERSISTENT_CELLS
                {
                    self.error(
                        ctx,
                        line,
                        "persist",
                        format!("at most {MAX_PERSISTENT_CELLS} values can be persistent; this variable is not saved"),
                    );
                } else if !self.persistent.contains(&d) {
                    self.persistent.push(d);
                    self.persistent.sort_unstable();
                    self.persistent_dirty = true;
                }
                V::I(0)
            }
            Fn::SetEnginePar => {
                self.set_engine_par(i(0), i(1), i(2), i(3), i(4), ctx, line);
                V::I(0)
            }
            Fn::GetEnginePar => V::I(self.get_engine_par(i(0), i(1), i(2), i(3), ctx, line)),
            Fn::GetModIdx => {
                let g = i(0);
                let name = s(1);
                V::I(
                    usize::try_from(g)
                        .ok()
                        .and_then(|g| self.info.groups.get(g))
                        .and_then(|g| g.modulators.iter().find(|m| m.0 == name))
                        .map_or(names::NI_NOT_FOUND, |m| m.1 as i32),
                )
            }
        })
    }

    fn read_lv(
        &mut self,
        lv: &LV,
        run: &mut Run,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) -> Result<i32, ScriptError> {
        Ok(match lv {
            LV::Int(s) => self.store.ints[*s],
            LV::Poly(p) => self.ev(run).map_or(0, |e| e.poly[*p]),
            LV::IElem(s, i) => {
                let i = self.eval(i, run, ctx)?.int();
                let n = self.store.iarr[*s].len();
                self.index(i, n, ctx, line)
                    .map_or(0, |i| self.store.iarr[*s][i])
            }
            _ => 0,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn play_note(
        &mut self,
        note: i32,
        vel: i32,
        offset: i32,
        dur: i32,
        run: &Run,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) -> i32 {
        if !(0..=127).contains(&note) || !(1..=127).contains(&vel) {
            self.warn(
                ctx,
                line,
                "play_note",
                format!("play_note({note}, {vel}, …): note 0..127 and velocity 1..127; clamped"),
            );
        }
        let key = note.clamp(0, 127) as u8;
        let vel = vel.clamp(1, 127) as u8;
        if offset != 0 {
            self.once(
                ctx,
                line,
                "play_note_offset",
                "play_note()'s sample offset is not supported; notes start at the zone start"
                    .into(),
            );
        }
        let parent_ev = run.ev.filter(|_| matches!(run.cb, Cb::Note | Cb::Release));
        let (frames, parent) = match dur {
            -1 => match parent_ev.and_then(|e| self.events.get(&e)) {
                Some(p) => (None, Some(p.note)),
                None => (None, None),
            },
            d if d > 0 => (Some(us_to_frames(d as i64, ctx.sample_rate())), None),
            0 => (None, None),
            d => {
                self.warn(
                    ctx,
                    line,
                    "play_note_dur",
                    format!("play_note: duration {d} µs; plays like 0 (the whole sample)"),
                );
                (None, None)
            }
        };
        let id = ctx.play_note(key, vel as f32 / 127.0, frames, parent);
        let now = ctx.now();
        let k = self.new_event(
            id,
            key,
            vel,
            true,
            now,
            if parent.is_some() { parent_ev } else { None },
        );
        if let Some(e) = self.events.get_mut(&k) {
            e.expires = frames.map(|f| now + f);
        }
        k
    }

    fn ignore_event(&mut self, id: i32, run: &Run, ctx: &mut Ctx<'_>, line: u32) {
        for k in self.targets(id, ctx, line, "ignore_event") {
            let Some(e) = self.events.get(&k) else {
                continue;
            };
            if ctx.event_id() == Some(e.note) && run.ev == Some(k) {
                ctx.ignore_event();
                if let Some(e) = self.events.get_mut(&k) {
                    if run.cb == Cb::Release {
                        e.release_ignored = true;
                    } else {
                        e.ignored = true;
                    }
                }
            } else {
                self.warn(
                    ctx,
                    line,
                    "ignore_event_late",
                    "ignore_event acts only on the callback's own event before its first wait(); nothing happens",
                );
            }
        }
    }

    fn change_key_or_velo(
        &mut self,
        key: bool,
        k: i32,
        x: i32,
        run: &Run,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) {
        let name = if key { "change_note" } else { "change_velo" };
        let (lo, hi) = if key { (0, 127) } else { (1, 127) };
        if !(lo..=hi).contains(&x) {
            self.warn(
                ctx,
                line,
                name,
                format!("{name}: {x} is outside {lo}..{hi}; clamped"),
            );
        }
        let x = x.clamp(lo, hi) as u8;
        let Some(e) = self.events.get_mut(&k) else {
            return;
        };
        let note = e.note;
        if key {
            e.key = x;
        } else {
            e.vel = x;
        }
        // the voice follows only before the first wait (ksp.md §3.4)
        if !run.waited && ctx.event_id() == Some(note) {
            if key {
                ctx.change_note(note, x);
            } else {
                ctx.change_velocity(note, x as f32 / 127.0);
            }
        }
    }

    fn group_mask(&mut self, allow: bool, g: i32, run: &Run, ctx: &mut Ctx<'_>, line: u32) {
        let name = if allow {
            "allow_group"
        } else {
            "disallow_group"
        };
        let n = self.info.groups.len();
        let bits: u64 = if g == names::ALL_GROUPS {
            u64::MAX
        } else if g >= 0 && (g as usize) < n.min(64) {
            1 << g
        } else if g >= 64 && (g as usize) < n {
            self.warn(
                ctx,
                line,
                name,
                format!(
                    "{name}({g}): only the first 64 groups can be chosen; group {g} always plays"
                ),
            );
            return;
        } else {
            self.warn(
                ctx,
                line,
                name,
                format!("{name}({g}): there is no group {g}"),
            );
            return;
        };
        let Some(k) = run.ev else {
            return;
        };
        let Some(e) = self.events.get_mut(&k) else {
            return;
        };
        if allow {
            e.groups |= bits;
        } else {
            e.groups &= !bits;
        }
        // only the instrument's own groups count: every one allowed is "all groups"
        if n < 64 {
            let own = (1u64 << n) - 1;
            e.groups = if e.groups & own == own {
                ALL_GROUPS
            } else {
                e.groups & own
            };
        }
        let (mask, note) = (e.groups, e.note);
        if !run.waited && ctx.event_id() == Some(note) {
            ctx.set_groups(mask);
        } else {
            self.warn(ctx, line, name, format!("{name} acts only before the voice starts (before the first wait()); nothing changes"));
        }
    }

    fn set_event_par(
        &mut self,
        id: i32,
        par: i32,
        x: i32,
        run: &Run,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) {
        if let Some(n) = self.unsupported_const(par).map(str::to_string) {
            self.unsupported(ctx, &n, line);
            return;
        }
        match par {
            0..=3 => {
                for k in self.targets(id, ctx, line, "set_event_par") {
                    if let Some(e) = self.events.get_mut(&k) {
                        e.pars[par as usize] = x;
                    }
                }
            }
            ev::VOLUME | ev::PAN | ev::TUNE => {
                for k in self.targets(id, ctx, line, "set_event_par") {
                    let Some(e) = self.events.get_mut(&k) else {
                        continue;
                    };
                    match par {
                        ev::VOLUME => e.vol = x,
                        ev::PAN => e.pan = x.clamp(-1000, 1000),
                        _ => e.tune = x,
                    }
                    let e = e.clone();
                    match par {
                        ev::VOLUME => self.send_vol(&e, ctx),
                        ev::PAN => self.send_pan(&e, ctx),
                        _ => self.send_tune(&e, ctx),
                    }
                }
            }
            ev::NOTE | ev::VELOCITY => {
                let name = if par == ev::NOTE {
                    "change_note"
                } else {
                    "change_velo"
                };
                if let Some(k) = self.one_target(id, ctx, line, name) {
                    self.change_key_or_velo(par == ev::NOTE, k, x, run, ctx, line);
                }
            }
            ev::REL_VELOCITY => {
                for k in self.targets(id, ctx, line, "set_event_par") {
                    if let Some(e) = self.events.get_mut(&k) {
                        e.rel_vel = x.clamp(0, 127) as u8;
                    }
                }
            }
            ev::MIDI_CHANNEL => {}
            ev::SOURCE | ev::PLAY_POS | ev::ZONE_ID => {
                self.warn(
                    ctx,
                    line,
                    "set_event_par_ro",
                    "set_event_par: this parameter is read-only; nothing changes",
                );
            }
            _ => self.warn(
                ctx,
                line,
                "set_event_par_par",
                format!("set_event_par: {par} is not an event parameter"),
            ),
        }
    }

    fn get_event_par(&mut self, id: i32, par: i32, ctx: &mut Ctx<'_>, line: u32) -> i32 {
        if let Some(n) = self.unsupported_const(par).map(str::to_string) {
            self.unsupported(ctx, &n, line);
            return 0;
        }
        let Some(k) = self.one_target(id, ctx, line, "get_event_par") else {
            return 0;
        };
        let Some(e) = self.events.get(&k).cloned() else {
            return 0;
        };
        let now = ctx.now();
        let sr = ctx.sample_rate();
        match par {
            0..=3 => e.pars[par as usize],
            ev::VOLUME => e.vol,
            ev::PAN => e.pan,
            ev::TUNE => e.tune,
            ev::NOTE => e.key as i32,
            ev::VELOCITY => e.vel as i32,
            ev::REL_VELOCITY => e.rel_vel as i32,
            ev::MIDI_CHANNEL => 0,
            ev::SOURCE => {
                if e.generated {
                    0
                } else {
                    -1
                }
            }
            // rendered time since the event began (the script runs ahead of the voices)
            ev::PLAY_POS => frames_to_us(now.saturating_sub(e.start), sr) as i32,
            ev::ZONE_ID => {
                if now <= e.start {
                    -1
                } else {
                    self.info
                        .zones
                        .iter()
                        .find(|z| {
                            (z.keys.0..=z.keys.1).contains(&e.key)
                                && (z.velocity.0..=z.velocity.1).contains(&e.vel)
                                && (z.group >= 64 || e.groups & (1 << z.group) != 0)
                        })
                        .map_or(-1, |z| z.id as i32)
                }
            }
            _ => {
                self.warn(
                    ctx,
                    line,
                    "get_event_par_par",
                    format!("get_event_par: {par} is not an event parameter"),
                );
                0
            }
        }
    }

    // ------------------------------------------------------------------ control parameters

    fn ui_widget(&mut self, ui_id: i32, ctx: &mut Ctx<'_>, line: u32, what: &str) -> Option<usize> {
        let d = ui_id.checked_sub(names::FIRST_UI_ID).filter(|d| *d >= 0)? as usize;
        if d >= self.prog.decls.len() {
            self.warn(ctx, line, what, format!("{what}: {ui_id} is not a UI id"));
            return None;
        }
        match self.widget_of_decl(d) {
            Some(w) => Some(w),
            None => {
                self.warn(
                    ctx,
                    line,
                    what,
                    format!(
                        "{what}: {}{} is not a widget",
                        self.prog.decls[d].prefix, self.prog.decls[d].name
                    ),
                );
                None
            }
        }
    }

    fn set_control_par(
        &mut self,
        ui_id: i32,
        par: i32,
        val: V,
        run: &mut Run,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) -> Result<(), ScriptError> {
        let what = if matches!(val, V::S(_)) {
            "set_control_par_str"
        } else {
            "set_control_par"
        };
        if let Some(n) = self.unsupported_const(par).map(str::to_string) {
            self.unsupported(ctx, &n, line);
            return Ok(());
        }
        let Some(w) = self.ui_widget(ui_id, ctx, line, what) else {
            if ui_id < names::FIRST_UI_ID {
                self.warn(ctx, line, what, format!("{what}: {ui_id} is not a UI id"));
            }
            return Ok(());
        };
        let text = matches!(
            par,
            cp::LABEL | cp::TEXT | cp::HELP | cp::SHORT_NAME | cp::AUTOMATION_NAME
        );
        if text != matches!(val, V::S(_)) {
            self.warn(
                ctx,
                line,
                what,
                if text {
                    format!("{what}: this parameter is text; use set_control_par_str")
                } else {
                    format!("{what}: this parameter is a number; use set_control_par")
                },
            );
            return Ok(());
        }
        let x = val.clone().int();
        let st = &mut self.widgets[w];
        match par {
            cp::NONE => {}
            cp::VALUE => {
                let slot = self.prog.decls[self.prog.widgets[w].decl].slot;
                let x = self.clamp_widget(w, x);
                self.assign(&LV::Int(slot), V::I(x), run, ctx, line)?;
            }
            cp::DEFAULT_VALUE => st.default = x,
            cp::UNIT => st.unit = x,
            cp::CUSTOM_ID => st.custom_id = x,
            cp::HIDE => st.hide = x,
            cp::POS_X => {
                st.pos[0] = x;
                st.pos_set = true;
            }
            cp::POS_Y => {
                st.pos[1] = x;
                st.pos_set = true;
            }
            cp::WIDTH => st.pos[2] = x,
            cp::HEIGHT => st.pos[3] = x,
            cp::ALLOW_AUTOMATION | cp::AUTOMATION_ID => {
                if !self.in_init {
                    self.warn(
                        ctx,
                        line,
                        what,
                        format!("{what}: automation settings can be set only in on init"),
                    );
                } else if par == cp::ALLOW_AUTOMATION {
                    st.allow_automation = x;
                } else if (0..=2047).contains(&x) {
                    st.automation_id = x;
                } else {
                    self.warn(
                        ctx,
                        line,
                        what,
                        format!("{what}: an automation id is 0..2047, not {x}"),
                    );
                }
            }
            cp::LABEL | cp::TEXT | cp::HELP | cp::SHORT_NAME | cp::AUTOMATION_NAME => {
                let t = self.limit(val.text(), ctx, line);
                let st = &mut self.widgets[w];
                match par {
                    cp::LABEL => st.label = t,
                    cp::TEXT => st.text = t,
                    cp::HELP => st.help = t,
                    cp::SHORT_NAME => st.short_name = t,
                    _ => st.automation_name = t,
                }
            }
            cp::MIN_VALUE
            | cp::MAX_VALUE
            | cp::TYPE
            | cp::NUM_ITEMS
            | cp::SELECTED_ITEM_IDX
            | cp::IDENTIFIER => {
                self.warn(
                    ctx,
                    line,
                    what,
                    format!("{what}: this parameter is read-only; nothing changes"),
                );
            }
            _ => self.warn(
                ctx,
                line,
                what,
                format!("{what}: {par} is not a control parameter Beast has; ignored"),
            ),
        }
        Ok(())
    }

    fn get_control_par(&mut self, ui_id: i32, par: i32, ctx: &mut Ctx<'_>, line: u32) -> i32 {
        if let Some(n) = self.unsupported_const(par).map(str::to_string) {
            self.unsupported(ctx, &n, line);
            return 0;
        }
        let Some(w) = self.ui_widget(ui_id, ctx, line, "get_control_par") else {
            return 0;
        };
        let wd = &self.prog.widgets[w];
        let value = self.store.ints[self.prog.decls[wd.decl].slot];
        let st = &self.widgets[w];
        let selected = st.menu.iter().position(|m| m.1 == value).unwrap_or(0) as i32;
        match par {
            // a menu's value parameter is its selected index (ksp.md §4.1)
            cp::VALUE if wd.kind == WidgetKind::Menu => selected,
            cp::VALUE => value,
            cp::DEFAULT_VALUE => st.default,
            cp::MIN_VALUE => self.widget_range(w).0,
            cp::MAX_VALUE => self.widget_range(w).1,
            cp::UNIT => st.unit,
            cp::ALLOW_AUTOMATION => {
                (wd.kind != WidgetKind::Button && st.allow_automation != 0) as i32
            }
            cp::AUTOMATION_ID => st.automation_id,
            cp::CUSTOM_ID => st.custom_id,
            cp::TYPE => match wd.kind {
                WidgetKind::Knob => 1,
                WidgetKind::Slider => 2,
                WidgetKind::Menu => 3,
                WidgetKind::Button => 4,
                WidgetKind::Switch => 5,
                WidgetKind::Label => 6,
            },
            cp::HIDE => st.hide,
            cp::POS_X => st.pos[0],
            cp::POS_Y => st.pos[1],
            cp::WIDTH => st.pos[2],
            cp::HEIGHT => st.pos[3],
            cp::NUM_ITEMS => st.menu.len() as i32,
            cp::SELECTED_ITEM_IDX => selected,
            _ => {
                self.warn(
                    ctx,
                    line,
                    "get_control_par",
                    format!("get_control_par: {par} is not a number parameter Beast has; 0"),
                );
                0
            }
        }
    }

    fn get_control_par_str(
        &mut self,
        ui_id: i32,
        par: i32,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) -> String {
        if let Some(n) = self.unsupported_const(par).map(str::to_string) {
            self.unsupported(ctx, &n, line);
            return String::new();
        }
        let Some(w) = self.ui_widget(ui_id, ctx, line, "get_control_par_str") else {
            return String::new();
        };
        let st = &self.widgets[w];
        match par {
            cp::LABEL => st.label.clone(),
            cp::TEXT => st.text.clone(),
            cp::HELP => st.help.clone(),
            cp::SHORT_NAME => st.short_name.clone(),
            cp::AUTOMATION_NAME => st.automation_name.clone(),
            cp::IDENTIFIER => self.prog.decls[self.prog.widgets[w].decl].name.clone(),
            _ => {
                self.warn(
                    ctx,
                    line,
                    "get_control_par_str",
                    format!("get_control_par_str: {par} is not a text parameter Beast has; \"\""),
                );
                String::new()
            }
        }
    }

    // ------------------------------------------------------------------ engine parameters

    #[allow(clippy::too_many_arguments)]
    fn set_engine_par(
        &mut self,
        par: i32,
        v: i32,
        group: i32,
        slot: i32,
        generic: i32,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) {
        if let Some(n) = self.unsupported_const(par).map(str::to_string) {
            self.unsupported(ctx, &n, line);
            return;
        }
        if !(ep::VOLUME..=ep::RELEASE).contains(&par) {
            self.warn(
                ctx,
                line,
                "set_engine_par",
                format!("set_engine_par: {par} is not an engine parameter Beast has; ignored"),
            );
            return;
        }
        if let Some(n) = [slot, generic]
            .iter()
            .find_map(|x| self.unsupported_const(*x))
            .map(str::to_string)
        {
            self.unsupported(ctx, &n, line);
            return;
        }
        let ignore = |vm: &mut Vm, ctx: &mut Ctx<'_>, why: &str| {
            vm.warn(
                ctx,
                line,
                "set_engine_par",
                format!("set_engine_par: {why}; ignored"),
            );
        };
        if !(0..=1_000_000).contains(&v) {
            ignore(self, ctx, &format!("{v} is outside 0..1000000"));
            return;
        }
        let n = self.info.groups.len() as i32;
        if group < -1 || group >= n {
            ignore(self, ctx, &format!("there is no group {group}"));
            return;
        }
        let f = v as f32 / 1_000_000.0;
        match par {
            ep::VOLUME | ep::PAN | ep::TUNE => {
                if slot != -1 || generic != -1 {
                    ignore(
                        self,
                        ctx,
                        "buses and effect slots have no Beast volume, pan or tune",
                    );
                    return;
                }
                let k = (par - ep::VOLUME) as usize;
                let x = match par {
                    ep::VOLUME => volume_db(v),
                    ep::PAN => (v as f32 - 500_000.0) / 500_000.0,
                    _ => (v as f32 - 500_000.0) / 500_000.0 * 36.0,
                };
                if group == -1 {
                    self.inst_level[k] = Some(x);
                    for g in 0..n as usize {
                        self.send_level(g, k, ctx);
                    }
                } else {
                    self.group_level[group as usize][k] = Some(x);
                    self.send_level(group as usize, k, ctx);
                }
            }
            ep::CUTOFF | ep::RESONANCE => {
                if group < 0 {
                    ignore(self, ctx, "Beast filters belong to groups; give a group");
                    return;
                }
                let g = &self.info.groups[group as usize];
                if slot != 0 || g.filter.is_none() || generic != -1 {
                    ignore(
                        self,
                        ctx,
                        &format!("group {group} has no filter in slot {slot}"),
                    );
                    return;
                }
                let id = g.id;
                if par == ep::CUTOFF {
                    ctx.set_group_param(id, EngineParam::Cutoff, 20.0 * 1000f32.powf(f));
                } else {
                    ctx.set_group_param(id, EngineParam::Resonance, 40.0 * f);
                }
            }
            _ => {
                if group < 0 {
                    ignore(self, ctx, "envelopes belong to groups; give a group");
                    return;
                }
                let g = &self.info.groups[group as usize];
                let amp = g.modulators.iter().any(|m| m.1 == 0 && slot == 0);
                if !amp || generic != -1 {
                    if g.modulators.iter().any(|m| m.1 as i32 == slot) {
                        self.unsupported(ctx, "the filter envelope's attack/release", line);
                    } else {
                        ignore(
                            self,
                            ctx,
                            &format!("group {group} has no envelope in modulator slot {slot}"),
                        );
                    }
                    return;
                }
                let id = g.id;
                let secs = (25_000f32.powf(f) - 1.0) / 1000.0;
                let p = if par == ep::ATTACK {
                    EngineParam::Attack
                } else {
                    EngineParam::Release
                };
                ctx.set_group_param(id, p, secs);
            }
        }
        self.engine_pars.insert((par, group, slot, generic), v);
    }

    /// Group `g`'s volume, pan or tune offset: the instrument's level plus the group's, over
    /// the group's saved value.
    fn send_level(&self, g: usize, k: usize, ctx: &mut Ctx<'_>) {
        let gi = &self.info.groups[g];
        let inst = self.inst_level[k].unwrap_or(0.0);
        let x = match (k, self.group_level[g][k]) {
            (0, Some(db)) => inst + db - gi.volume_db,
            (_, Some(v)) => inst + v,
            (_, None) => inst,
        };
        let p = match k {
            0 => EngineParam::Volume,
            1 => EngineParam::Pan,
            _ => EngineParam::Tune,
        };
        ctx.set_group_param(gi.id, p, if k == 0 { x.max(-144.0) } else { x });
    }

    fn get_engine_par(
        &mut self,
        par: i32,
        group: i32,
        slot: i32,
        generic: i32,
        ctx: &mut Ctx<'_>,
        line: u32,
    ) -> i32 {
        if let Some(n) = self.unsupported_const(par).map(str::to_string) {
            self.unsupported(ctx, &n, line);
            return 0;
        }
        if let Some(v) = self.engine_pars.get(&(par, group, slot, generic)) {
            return *v;
        }
        let g = usize::try_from(group)
            .ok()
            .and_then(|g| self.info.groups.get(g));
        // the value the curve gives for the current Beast parameter
        match (par, g) {
            (ep::VOLUME, Some(g)) => volume_value(g.volume_db),
            (ep::VOLUME, None) => 630_000,
            (ep::PAN | ep::TUNE, _) => 500_000,
            (ep::CUTOFF, Some(g)) => g.filter.map_or(0, |f| {
                ((f.0.max(20.0) / 20.0).ln() / 1000f32.ln() * 1e6).clamp(0.0, 1e6) as i32
            }),
            (ep::RESONANCE, Some(g)) => g
                .filter
                .map_or(0, |f| (f.1 / 40.0 * 1e6).clamp(0.0, 1e6) as i32),
            (ep::ATTACK | ep::RELEASE, Some(g)) => {
                let s = if par == ep::ATTACK {
                    g.attack
                } else {
                    g.release
                };
                ((s * 1000.0 + 1.0).ln() / 25_000f32.ln() * 1e6).clamp(0.0, 1e6) as i32
            }
            _ => {
                self.warn(
                    ctx,
                    line,
                    "get_engine_par",
                    "get_engine_par: nothing Beast has answers to this address; 0",
                );
                0
            }
        }
    }
}

/// `$ENGINE_PAR_VOLUME` to dB (ksp.md Part 5, Beast-chosen): 630000 = 0 dB, +12 dB at
/// 1000000, −60 dB just above 0, silence at 0.
fn volume_db(v: i32) -> f32 {
    let v = v as f32;
    if v <= 0.0 {
        -144.0
    } else if v >= 630_000.0 {
        12.0 * (v - 630_000.0) / 370_000.0
    } else {
        60.0 * (v - 630_000.0) / 630_000.0
    }
}

fn volume_value(db: f32) -> i32 {
    if db >= 0.0 {
        (630_000.0 + db / 12.0 * 370_000.0).min(1e6) as i32
    } else if db <= -60.0 {
        0
    } else {
        (630_000.0 + db / 60.0 * 630_000.0) as i32
    }
}
