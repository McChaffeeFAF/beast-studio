//! The Luau engine (M3b/T3): Luau through `mlua`, hardened as the M3b/T1a spike found it
//! must be (`docs/formats/m3b-dependencies.md`, conditions 1-7), behind the host API of
//! `docs/formats/script-host.md`. The script author's reference is `docs/formats/luau-api.md`.
//!
//! # The sandbox
//!
//! - One Luau state per script instance (so per instrument instance), made and dropped on the
//!   script thread: without mlua's `send` feature a `Lua` is not `Send`.
//! - Before `sandbox(true)` the host removes [`REMOVED_GLOBALS`] (mlua's filesystem `require`
//!   first of all: the sandbox alone leaves it reachable), replaces `math.random` with the
//!   host's seeded stream (`Ctx::random`) and removes `math.randomseed`.
//! - Scripts are loaded as **text only** (`ChunkMode::Text`): `Lua::load` would otherwise run
//!   Luau bytecode handed to it as a script.
//! - The globals left are pinned by a test ([`GLOBALS`]), so a Luau upgrade that adds one
//!   fails until someone reviews it.
//!
//! # Budget and memory
//!
//! - The interrupt hook counts **interrupt points** (calls, returns, loop back-edges, string
//!   pattern steps) for the callback that runs. Past the callback's budget the hook raises an
//!   error at **every** later interrupt, so a script's `pcall` cannot swallow it: the next
//!   interrupt outside the `pcall` stops the callback. The overrun is detected from a flag the
//!   hook sets, never from the error text (a script can raise that text itself).
//! - The count is deterministic with the compiler settings pinned: [`OPT_LEVEL`] 1 and
//!   [`DEBUG_LEVEL`] 1, Luau [`LUAU_VERSION`] through mlua [`MLUA_VERSION`].
//! - The memory cap is Luau's allocator limit (`Budget::memory_bytes`). An allocation over it
//!   fails; when that error reaches the host the script is stopped for good. A script can
//!   swallow the error with `pcall` (the refused allocation still never happens); the cap and
//!   the budget together are the runaway guard.
//!
//! # Callbacks and `wait`
//!
//! Every callback runs in its own coroutine, so `wait(frames)` can suspend it: the host sets a
//! timer, and when it is due the coroutine is resumed as that time's timer callback (with a
//! fresh budget). A reset (transport stop, seek, play start) abandons suspended callbacks.

use crate::engine::{Budget, Ctx, ScriptEngine, ScriptError};
use crate::types::*;
use mlua::chunk::{ChunkMode, Compiler};
use mlua::thread::ThreadStatus;
use mlua::{Error, Function, Lua, MultiValue, Table, Thread, Value, VmState};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::rc::Rc;

/// The Luau release built in (vendored by `luau0-src 0.24.1+luau748`). Part of the
/// determinism contract: a Luau upgrade can change every interrupt count, and so every
/// budget and every render of a script near its budget.
pub const LUAU_VERSION: &str = "0.748";

/// The `mlua` release the host is written against (pinned `=0.12.3` in `Cargo.toml`).
pub const MLUA_VERSION: &str = "0.12.3";

/// The Luau compiler's optimisation level, pinned. Level 2 inlines small local functions,
/// which removes their calls and returns from the interrupt count (T1a measured 301 interrupts
/// at level 1 and 101 at level 2 for the same loop).
pub const OPT_LEVEL: u8 = 1;

/// The Luau compiler's debug level, pinned: 1 keeps line numbers (errors and `log` name their
/// line) and is Luau's default. It does not change the bytecode's control flow.
pub const DEBUG_LEVEL: u8 = 1;

/// The chunk name scripts are compiled under; errors read `script:<line>: ...`.
pub const CHUNK_NAME: &str = "script";

/// Global names removed before the sandbox is switched on (T1a condition 2):
///
/// - `require`: mlua installs a **filesystem** `require` that survives `sandbox(true)`.
/// - `loadstring`: run-time compilation; a script could build code the editor never saw.
/// - `os`: only wall-clock functions are left in Luau's `os`.
/// - `collectgarbage`, `gcinfo`: heap sizes are not deterministic output.
/// - `getfenv`, `setfenv`: they switch off Luau's fast-environment optimisations.
/// - `print`: writes to the host's stdout; scripts use `log`.
pub const REMOVED_GLOBALS: &[&str] = &[
    "require",
    "loadstring",
    "os",
    "collectgarbage",
    "getfenv",
    "setfenv",
    "gcinfo",
    "print",
];

/// The host functions a script sees (`docs/formats/luau-api.md`).
pub const HOST_GLOBALS: &[&str] = &[
    "change_pan",
    "change_tune",
    "change_volume",
    "event_id",
    "ignore_event",
    "log",
    "ms",
    "now",
    "play_note",
    "release_note",
    "sample_rate",
    "set_control",
    "set_group_param",
    "set_timer",
    "set_zone_param",
    "wait",
];

/// Every global a script sees, sorted: Luau 0.748's safe libraries after
/// [`REMOVED_GLOBALS`], plus [`HOST_GLOBALS`]. Asserted by a test: anything new here after a
/// Luau or mlua upgrade needs a sandbox review before the test is updated.
pub const GLOBALS: &str = "_G _VERSION assert bit32 buffer change_pan change_tune change_volume coroutine debug error event_id getmetatable ignore_event ipairs log math ms newproxy next now pairs pcall play_note rawequal rawget rawlen rawset release_note sample_rate select set_control set_group_param set_timer set_zone_param setmetatable string table tonumber tostring type typeof unpack utf8 vector wait xpcall";

/// Timer tokens with this bit resume a suspended `wait`; script tokens stay below 2^53.
const WAIT_TOKEN: u64 = 1 << 63;

/// The longest log line kept, bytes.
const LOG_LINE_MAX: usize = 1000;

/// What the host functions share with the engine.
struct Shared {
    /// The callback's context while one runs, else null.
    ctx: Cell<*mut Ctx<'static>>,
    /// Interrupt points counted in the running callback, and its limit.
    count: Cell<u64>,
    limit: Cell<u64>,
    /// The budget ran out: sticky for the rest of the callback.
    over: Cell<bool>,
    /// A `wait(frames)` the running callback asked for.
    wait: Cell<Option<u64>>,
    /// The coroutine the running callback runs in (`wait` must be called from it).
    thread: Cell<*const c_void>,
    /// Luau's own `tostring`, for the numbers `log` prints.
    tostring: RefCell<Option<Function>>,
}

impl Shared {
    /// Runs `f` with the callback's context, or fails when no callback runs (a function kept
    /// and called from somewhere the host does not run).
    fn ctx<R>(&self, f: impl FnOnce(&mut Ctx<'static>) -> R) -> mlua::Result<R> {
        let p = self.ctx.get();
        if p.is_null() {
            return Err(Error::runtime("host functions work only inside a callback"));
        }
        // SAFETY: `ctx` is set by `LuauEngine::resume` to the `Ctx` of the callback it runs,
        // which outlives the resume, and nothing else touches that `Ctx` until the resume
        // returns and clears the pointer. Host functions run only inside that resume (they are
        // Luau functions, called by the script, on this thread), and they do not keep the
        // reference.
        Ok(f(unsafe { &mut *p }))
    }
}

/// One script instance in its own Luau state.
pub struct LuauEngine {
    lua: Lua,
    sh: Rc<Shared>,
    source: String,
    /// Suspended `wait`s by token.
    waiting: HashMap<u64, Thread>,
    next_wait: u64,
    memory_cap: usize,
    stopped: Option<String>,
}

impl LuauEngine {
    /// A hardened state for `source` (compiled in **init**, where its errors are logged with
    /// their line).
    pub fn new(source: &str) -> Result<Self, String> {
        Self::build(source).map_err(|e| format!("the Luau state could not be made: {e}"))
    }

    fn build(source: &str) -> mlua::Result<Self> {
        let lua = Lua::new();
        lua.set_compiler(
            Compiler::new()
                .set_optimization_level(OPT_LEVEL)
                .set_debug_level(DEBUG_LEVEL),
        );
        let sh = Rc::new(Shared {
            ctx: Cell::new(std::ptr::null_mut()),
            count: Cell::new(0),
            limit: Cell::new(u64::MAX),
            over: Cell::new(false),
            wait: Cell::new(None),
            thread: Cell::new(std::ptr::null()),
            tostring: RefCell::new(None),
        });
        let g = lua.globals();
        *sh.tostring.borrow_mut() = Some(g.get("tostring")?);
        for name in REMOVED_GLOBALS {
            g.raw_set(*name, Value::Nil)?;
        }
        install_random(&lua, &sh)?;
        install_host(&lua, &sh)?;
        lua.sandbox(true)?;
        let hook = sh.clone();
        lua.set_interrupt(move |_| {
            let n = hook.count.get() + 1;
            hook.count.set(n);
            if n > hook.limit.get() {
                hook.over.set(true);
                return Err(Error::runtime("the callback ran past its budget"));
            }
            Ok(VmState::Continue)
        });
        Ok(LuauEngine {
            lua,
            sh,
            source: source.to_string(),
            waiting: HashMap::new(),
            next_wait: 0,
            memory_cap: 0,
            stopped: None,
        })
    }

    /// Runs (or resumes) `thread` as one callback under `ctx`'s budget.
    fn resume(
        &mut self,
        ctx: &mut Ctx<'_>,
        thread: &Thread,
        args: MultiValue,
    ) -> Result<(), ScriptError> {
        let sh = &self.sh;
        // the lifetime is erased for the length of the resume (see `Shared::ctx`)
        #[allow(clippy::unnecessary_cast)]
        sh.ctx.set(ctx as *mut Ctx<'_> as *mut Ctx<'static>);
        sh.count.set(0);
        sh.limit.set(ctx.limit.saturating_sub(ctx.used));
        sh.over.set(false);
        sh.wait.set(None);
        sh.thread.set(thread.to_pointer());
        let r = thread.resume::<MultiValue>(args);
        sh.ctx.set(std::ptr::null_mut());
        sh.thread.set(std::ptr::null());
        let _ = ctx.charge(sh.count.get());
        if sh.over.get() {
            return Err(ScriptError::overrun());
        }
        match r {
            Err(e) => {
                if is_memory(&e) {
                    self.stopped = Some(format!(
                        "it reached its memory cap of {} bytes",
                        self.memory_cap
                    ));
                }
                Err(script_error(&e))
            }
            Ok(_) if thread.status() == ThreadStatus::Resumable => match sh.wait.take() {
                Some(frames) => {
                    let token = WAIT_TOKEN | self.next_wait;
                    self.next_wait = (self.next_wait + 1) & !WAIT_TOKEN;
                    self.waiting.insert(token, thread.clone());
                    ctx.set_timer(frames, token);
                    Ok(())
                }
                None => Err(ScriptError::new(
                    None,
                    "the callback yielded outside wait(): use wait(frames) to pause a callback",
                )),
            },
            Ok(_) => Ok(()),
        }
    }

    /// Calls the global callback `name` (if the script defines it) with `args`.
    fn call(&mut self, ctx: &mut Ctx<'_>, name: &str, args: MultiValue) -> Result<(), ScriptError> {
        let f = match self.lua.globals().get::<Value>(name) {
            Ok(Value::Function(f)) => f,
            Ok(Value::Nil) => return Ok(()),
            Ok(other) => {
                return Err(ScriptError::new(
                    None,
                    format!("{name} is a {}, not a function", other.type_name()),
                ));
            }
            Err(e) => return Err(script_error(&e)),
        };
        let thread = self.lua.create_thread(f).map_err(|e| self.fail(&e))?;
        self.resume(ctx, &thread, args)
    }

    /// An error outside a running callback (making a table or a coroutine).
    fn fail(&mut self, e: &Error) -> ScriptError {
        if is_memory(e) {
            self.stopped = Some(format!(
                "it reached its memory cap of {} bytes",
                self.memory_cap
            ));
        }
        script_error(e)
    }

    fn table(&mut self, fields: &[(&str, f64)]) -> Result<Table, ScriptError> {
        let t = self
            .lua
            .create_table_with_capacity(0, fields.len())
            .map_err(|e| self.fail(&e))?;
        for (k, v) in fields {
            t.raw_set(*k, *v).map_err(|e| self.fail(&e))?;
        }
        Ok(t)
    }
}

impl ScriptEngine for LuauEngine {
    fn language(&self) -> &str {
        "luau"
    }

    fn set_budget(&mut self, budget: Budget) {
        self.memory_cap = budget.memory_bytes;
        let _ = self.lua.set_memory_limit(budget.memory_bytes);
    }

    /// Compiles the script (text only), runs its top level, then its `on_init`. Any failure
    /// here stops the script for good: the instrument plays unscripted.
    fn init(&mut self, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        let r = self.init_inner(ctx);
        if r.is_err() && self.stopped.is_none() {
            self.stopped = Some("its init failed".into());
        }
        r
    }

    fn on_event(&mut self, event: &ScriptEvent, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        match *event {
            ScriptEvent::NoteOn {
                id,
                key,
                velocity,
                pan,
                tune,
            } => {
                let t = self.table(&[
                    ("id", id as f64),
                    ("key", key as f64),
                    ("velocity", velocity as f64),
                    ("pan", pan as f64),
                    ("tune", tune as f64),
                ])?;
                self.call(ctx, "on_note", MultiValue::from_vec(vec![Value::Table(t)]))
            }
            ScriptEvent::NoteOff { id, key, velocity } => {
                let t = self.table(&[
                    ("id", id as f64),
                    ("key", key as f64),
                    ("velocity", velocity as f64),
                ])?;
                self.call(
                    ctx,
                    "on_release",
                    MultiValue::from_vec(vec![Value::Table(t)]),
                )
            }
            ScriptEvent::Controller { controller, value } => self.call(
                ctx,
                "on_controller",
                MultiValue::from_vec(vec![
                    Value::Number(controller as f64),
                    Value::Number(value as f64),
                ]),
            ),
            ScriptEvent::Control { control, value } => self.call(
                ctx,
                "on_control",
                MultiValue::from_vec(vec![
                    Value::Number(control as f64),
                    Value::Number(value as f64),
                ]),
            ),
            ScriptEvent::Timer { token } if token & WAIT_TOKEN != 0 => {
                match self.waiting.remove(&token) {
                    Some(thread) => self.resume(ctx, &thread, MultiValue::new()),
                    None => Ok(()),
                }
            }
            ScriptEvent::Timer { token } => self.call(
                ctx,
                "on_timer",
                MultiValue::from_vec(vec![Value::Number(token as f64)]),
            ),
        }
    }

    /// A fresh state: suspended callbacks are abandoned (their timers are gone with the
    /// host's) and every script variable goes, so the host's re-run of init starts the script
    /// as a new instance would (live after a stop equals a fresh offline render).
    fn reset(&mut self) {
        self.waiting.clear();
        if let Ok(mut fresh) = Self::build(&self.source) {
            fresh.memory_cap = self.memory_cap;
            if self.memory_cap > 0 {
                let _ = fresh.lua.set_memory_limit(self.memory_cap);
            }
            *self = fresh;
        }
    }

    fn fresh_on_reset(&self) -> bool {
        true
    }

    fn memory_used(&self) -> usize {
        self.lua.used_memory()
    }

    fn stopped(&self) -> Option<String> {
        self.stopped.clone()
    }
}

impl LuauEngine {
    fn init_inner(&mut self, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        let chunk = self
            .lua
            .load(self.source.as_str())
            .set_name(format!("={CHUNK_NAME}"))
            .set_mode(ChunkMode::Text)
            .into_function();
        let chunk = match chunk {
            Ok(f) => f,
            Err(e) => {
                self.stopped = Some(if matches!(e, Error::SyntaxError { .. }) {
                    "it does not compile".into()
                } else {
                    "it could not be loaded".into()
                });
                return Err(script_error(&e));
            }
        };
        let thread = self.lua.create_thread(chunk).map_err(|e| self.fail(&e))?;
        self.resume(ctx, &thread, MultiValue::new())?;
        self.call(ctx, "on_init", MultiValue::new())
    }
}

// ------------------------------------------------------------------------ host functions

/// `math.random` from the host's seeded stream; `math.randomseed` removed (the seed belongs
/// to the render).
fn install_random(lua: &Lua, sh: &Rc<Shared>) -> mlua::Result<()> {
    let math: Table = lua.globals().get("math")?;
    let s = sh.clone();
    math.raw_set(
        "random",
        lua.create_function(move |_, (a, b): (Option<f64>, Option<f64>)| {
            s.ctx(|ctx| match (a, b) {
                (None, _) => Ok(Value::Number(ctx.random())),
                (Some(m), None) => {
                    let m = int(m, "random", "m")?;
                    if m < 1 {
                        return Err(Error::runtime("bad argument to random: interval is empty"));
                    }
                    Ok(Value::Number(ctx.random_range(1, m) as f64))
                }
                (Some(lo), Some(hi)) => {
                    let (lo, hi) = (int(lo, "random", "m")?, int(hi, "random", "n")?);
                    if hi < lo {
                        return Err(Error::runtime("bad argument to random: interval is empty"));
                    }
                    Ok(Value::Number(ctx.random_range(lo, hi) as f64))
                }
            })?
        })?,
    )?;
    math.raw_set("randomseed", Value::Nil)?;
    Ok(())
}

/// An integer argument (Luau numbers are doubles).
fn int(x: f64, f: &str, what: &str) -> mlua::Result<i64> {
    if x.fract() != 0.0 || !x.is_finite() || x.abs() > 9.007_199_254_740_992e15 {
        return Err(Error::runtime(format!(
            "bad argument to {f}: {what} must be a whole number, got {x}"
        )));
    }
    Ok(x as i64)
}

fn note_id(x: f64, f: &str) -> mlua::Result<NoteId> {
    let v = int(x, f, "the note id")?;
    u32::try_from(v)
        .map_err(|_| Error::runtime(format!("bad argument to {f}: {v} is not a note id")))
}

fn key(x: f64, f: &str) -> mlua::Result<u8> {
    let v = int(x, f, "the key")?;
    if !(0..=127).contains(&v) {
        return Err(Error::runtime(format!(
            "bad argument to {f}: key {v} is outside 0..127"
        )));
    }
    Ok(v as u8)
}

fn frames(x: f64, f: &str) -> mlua::Result<u64> {
    let v = int(x, f, "the frame count")?;
    if v < 1 {
        return Err(Error::runtime(format!(
            "bad argument to {f}: {v} frames; at least 1"
        )));
    }
    Ok(v as u64)
}

fn param(name: &str, f: &str) -> mlua::Result<EngineParam> {
    Ok(match name {
        "gain" => EngineParam::Gain,
        "volume" => EngineParam::Volume,
        "pan" => EngineParam::Pan,
        "tune" => EngineParam::Tune,
        "cutoff" => EngineParam::Cutoff,
        "resonance" => EngineParam::Resonance,
        "attack" => EngineParam::Attack,
        "release" => EngineParam::Release,
        other => {
            return Err(Error::runtime(format!(
                "bad argument to {f}: unknown parameter {other:?} (gain, volume, pan, tune, cutoff, resonance, attack, release)"
            )));
        }
    })
}

/// The script line running now (the innermost Luau frame).
fn current_line(lua: &Lua) -> Option<u32> {
    (0..8).find_map(|level| {
        lua.inspect_stack(level, |d| {
            if d.source().what == "C" {
                None
            } else {
                d.current_line().map(|l| l as u32)
            }
        })
        .flatten()
    })
}

fn install_host(lua: &Lua, sh: &Rc<Shared>) -> mlua::Result<()> {
    let g = lua.globals();
    macro_rules! host {
        ($name:literal, $f:expr) => {
            g.raw_set($name, lua.create_function($f)?)?;
        };
    }
    let s = sh.clone();
    host!("play_note", move |_,
                             (k, v, d, p): (
        f64,
        f64,
        Option<f64>,
        Option<f64>
    )| {
        let k = key(k, "play_note")?;
        let d = d.map(|d| frames(d, "play_note")).transpose()?;
        let p = p.map(|p| note_id(p, "play_note")).transpose()?;
        if !v.is_finite() {
            return Err(Error::runtime("bad argument to play_note: velocity"));
        }
        s.ctx(|c| c.play_note(k, v as f32, d, p) as f64)
    });
    let s = sh.clone();
    host!("release_note", move |_, id: f64| {
        let id = note_id(id, "release_note")?;
        s.ctx(|c| c.release_note(id))
    });
    let s = sh.clone();
    host!("ignore_event", move |_, ()| s.ctx(|c| c.ignore_event()));
    let s = sh.clone();
    host!("event_id", move |_, ()| s
        .ctx(|c| c.event_id().map(|i| i as f64)));
    let s = sh.clone();
    host!("now", move |_, ()| s.ctx(|c| c.now() as f64));
    let s = sh.clone();
    host!("sample_rate", move |_, ()| s.ctx(|c| c.sample_rate()));
    let s = sh.clone();
    host!("ms", move |_, x: f64| s
        .ctx(|c| (x * c.sample_rate() / 1000.0).round()));
    for (name, which) in [
        ("change_tune", 0u8),
        ("change_volume", 1),
        ("change_pan", 2),
    ] {
        let s = sh.clone();
        g.raw_set(
            name,
            lua.create_function(move |_, (id, x, rel): (f64, f64, Option<bool>)| {
                let id = note_id(id, name)?;
                if !x.is_finite() {
                    return Err(Error::runtime(format!("bad argument to {name}: {x}")));
                }
                let rel = rel.unwrap_or(false);
                s.ctx(|c| match which {
                    0 => c.change_tune(id, x as f32, rel),
                    1 => c.change_volume(id, x as f32, rel),
                    _ => c.change_pan(id, x as f32, rel),
                })
            })?,
        )?;
    }
    for (name, zone) in [("set_group_param", false), ("set_zone_param", true)] {
        let s = sh.clone();
        g.raw_set(
            name,
            lua.create_function(move |_, (id, p, x): (f64, String, f64)| {
                let id = u32::try_from(int(id, name, "the id")?)
                    .map_err(|_| Error::runtime(format!("bad argument to {name}: id")))?;
                let p = param(&p, name)?;
                if !x.is_finite() {
                    return Err(Error::runtime(format!("bad argument to {name}: {x}")));
                }
                s.ctx(|c| {
                    if zone {
                        c.set_zone_param(id, p, x as f32)
                    } else {
                        c.set_group_param(id, p, x as f32)
                    }
                })
            })?,
        )?;
    }
    let s = sh.clone();
    host!("set_control", move |_, (id, x): (f64, f64)| {
        let id = u32::try_from(int(id, "set_control", "the control id")?)
            .map_err(|_| Error::runtime("bad argument to set_control: id"))?;
        if !x.is_finite() {
            return Err(Error::runtime(format!("bad argument to set_control: {x}")));
        }
        s.ctx(|c| c.set_control(id, x as f32))
    });
    let s = sh.clone();
    host!("set_timer", move |_, (n, token): (f64, f64)| {
        let n = frames(n, "set_timer")?;
        let token = int(token, "set_timer", "the token")?;
        if token < 0 {
            return Err(Error::runtime(
                "bad argument to set_timer: the token must be 0 or more",
            ));
        }
        s.ctx(|c| c.set_timer(n, token as u64))
    });
    let s = sh.clone();
    host!("log", move |lua, args: MultiValue| {
        let mut text = String::new();
        for (i, v) in args.iter().enumerate() {
            if i > 0 {
                text.push(' ');
            }
            text.push_str(&show(&s, v));
        }
        let mut text = sanitize(&text);
        if text.len() > LOG_LINE_MAX {
            let mut cut = LOG_LINE_MAX;
            while !text.is_char_boundary(cut) {
                cut -= 1;
            }
            text.truncate(cut);
            text.push('…');
        }
        let line = current_line(lua);
        s.ctx(|c| c.log(LogLevel::Info, line, text))
    });
    // `wait(frames)`: record the request, then yield the callback's coroutine
    let s = sh.clone();
    let request = lua.create_function(move |lua, n: f64| {
        let n = frames(n, "wait")?;
        if lua.current_thread().to_pointer() != s.thread.get() {
            return Err(Error::runtime(
                "wait() works in a callback, not inside a coroutine the script made",
            ));
        }
        s.wait.set(Some(n));
        Ok(())
    })?;
    let co: Table = g.get("coroutine")?;
    let yield_fn: Function = co.get("yield")?;
    let wait: Function = lua
        .load("local request, yield = ...\nreturn function(frames) request(frames) yield() end")
        .set_name("=wait")
        .set_mode(ChunkMode::Text)
        .call((request, yield_fn))?;
    g.raw_set("wait", wait)?;
    Ok(())
}

/// A value as `log` prints it: numbers as Luau prints them, strings as they are, anything
/// with an address (tables, functions, coroutines) by its type name only.
fn show(sh: &Shared, v: &Value) -> String {
    match v {
        Value::Nil => "nil".into(),
        Value::Boolean(b) => b.to_string(),
        Value::Integer(_) | Value::Number(_) => sh
            .tostring
            .borrow()
            .as_ref()
            .and_then(|f| f.call::<String>(v.clone()).ok())
            .unwrap_or_else(|| "?".into()),
        Value::String(s) => s.to_string_lossy(),
        // a host error caught by the script's `pcall`: its message
        Value::Error(e) => script_error(e).message,
        other => other.type_name().to_string(),
    }
}

/// Replaces addresses (`table: 0x0000...`) with `<address>`: they differ between runs and
/// must never reach the log a test compares.
pub fn sanitize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("0x") {
        let (head, tail) = rest.split_at(i);
        let hex = tail[2..]
            .bytes()
            .take_while(|b| b.is_ascii_hexdigit())
            .count();
        let typed = [
            "table: ",
            "function: ",
            "thread: ",
            "userdata: ",
            "buffer: ",
        ]
        .iter()
        .any(|p| head.ends_with(p));
        out.push_str(head);
        if typed && hex >= 4 {
            out.push_str("<address>");
            rest = &tail[2 + hex..];
        } else {
            out.push_str("0x");
            rest = &tail[2..];
        }
    }
    out.push_str(rest);
    out
}

fn is_memory(e: &Error) -> bool {
    match e {
        Error::MemoryError(_) => true,
        Error::CallbackError { cause, .. } => is_memory(cause),
        Error::WithContext { cause, .. } => is_memory(cause),
        _ => false,
    }
}

/// The innermost cause of an error (a host function's own message, not the wrapper).
fn root(e: &Error) -> &Error {
    match e {
        Error::CallbackError { cause, .. } => root(cause),
        Error::WithContext { cause, .. } => root(cause),
        e => e,
    }
}

/// The first `script:<line>:` in `s`.
fn line_in(s: &str) -> Option<u32> {
    let pat = format!("{CHUNK_NAME}:");
    let mut from = 0;
    while let Some(i) = s[from..].find(&pat) {
        let at = from + i + pat.len();
        let digits: String = s[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && s[at + digits.len()..].starts_with(':') {
            // the chunk name must start a word ("[string ...]" names never match)
            let start_ok = from + i == 0
                || !s.as_bytes()[from + i - 1].is_ascii_alphanumeric()
                    && s.as_bytes()[from + i - 1] != b'_';
            if start_ok {
                return digits.parse().ok();
            }
        }
        from = at;
    }
    None
}

/// An `mlua` error as a script error: its line, and its first line of text without the
/// `script:<line>:` prefix and without addresses.
fn script_error(e: &Error) -> ScriptError {
    let full = e.to_string();
    let line = line_in(&full);
    let msg = match root(e) {
        Error::SyntaxError { message, .. } => message.clone(),
        Error::RuntimeError(m) => m.clone(),
        Error::MemoryError(_) => "not enough memory: the script reached its memory cap".into(),
        other => other.to_string(),
    };
    let first = msg.lines().next().unwrap_or("").trim();
    let first = match line_in(first) {
        Some(n) => {
            let p = format!("{CHUNK_NAME}:{n}:");
            first
                .find(&p)
                .map_or(first, |i| first[i + p.len()..].trim())
        }
        None => first,
    };
    ScriptError::new(line, sanitize(first))
}

#[cfg(test)]
mod tests;
