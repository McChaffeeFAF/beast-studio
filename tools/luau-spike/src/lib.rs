//! M3b/T1a spike: can Beast Studio embed Luau through `mlua` (feature `luau`)?
//!
//! Throwaway. This crate is never merged; only its findings are kept, in
//! `docs/formats/m3b-dependencies.md` on the M3b/T1b branch. The tests in `tests/` are the
//! proofs; this file is the small host they share.
//!
//! The host here is what M3b's script host would need at minimum:
//! - a Luau state with the sandbox on and the escape hatches removed **before** the sandbox
//!   is switched on (after `luaL_sandbox` the globals are a read-only proxy whose `__index`
//!   still reaches the original table, so removing a name afterwards does not hide it);
//! - a deterministic budget counted at Luau's interrupt points (see `tests/budget.rs`);
//! - a memory cap;
//! - a host-seeded `math.random`.
#![cfg(feature = "luau")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub use mlua;
use mlua::chunk::Compiler;
use mlua::{Error, Function, IntoLuaMulti, Lua, Result, Value, VmState};

/// The Luau compiler optimisation level the host pins. The interrupt count depends on it
/// (level 2 inlines small local functions, so their calls and returns disappear), so the
/// level is part of the determinism contract, like the Luau version itself.
pub const OPT_LEVEL: u8 = 1;

/// Global names removed before the sandbox is switched on.
///
/// - `require`: mlua installs a **filesystem** `require` (`FsRequirer`) by default, and
///   `Lua::sandbox(true)` does not remove it (`tests/sandbox.rs` proves it reads a file).
/// - `loadstring`: compiles text at run time (mlua refuses bytecode); not needed, and it
///   would let a script build code the editor never saw.
/// - `os`: Luau's `os` has only `clock`, `date`, `difftime` and `time`, all harmless but
///   all wall-clock, which breaks determinism.
/// - `collectgarbage`: under the sandbox only `"count"` works, and that number is not
///   part of the deterministic output.
/// - `getfenv`/`setfenv`: harmless under the sandbox (they cannot reach the host), but
///   they switch off Luau's safe-environment optimisations, so the host drops them.
/// - `gcinfo`: returns the heap size, which is not deterministic output.
/// - `print`: writes to the host process's stdout; M3b replaces it with the script log.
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

/// Why a callback stopped early.
pub const BUDGET_MESSAGE: &str = "script budget exceeded";

/// A sandboxed Luau state with a budget and a memory cap.
///
/// Without mlua's `send` feature a `Lua` is not `Send`, so it must be created, used and
/// dropped on the script thread (`tests/threading.rs`). Proof:
///
/// ```compile_fail
/// fn assert_send<T: Send>() {}
/// assert_send::<luau_spike::mlua::Lua>();
/// ```
pub struct Sandbox {
    pub lua: Lua,
    count: Rc<Cell<u64>>,
    limit: Rc<Cell<u64>>,
    /// Actions a callback emitted through the host function `emit(n)`.
    pub actions: Rc<RefCell<Vec<i64>>>,
}

impl Sandbox {
    /// A hardened sandbox: `REMOVED_GLOBALS` gone, `math.random` host-seeded, the sandbox
    /// on, then the memory cap. `memory_cap` is in bytes (0 = none).
    pub fn new(memory_cap: usize, seed: u64) -> Result<Self> {
        Self::with_options(memory_cap, seed, false)
    }

    /// As `new`; `strict_pcall` also installs the host `pcall` (see `install_strict_pcall`
    /// for what it closes and what it costs).
    pub fn with_options(memory_cap: usize, seed: u64, strict_pcall: bool) -> Result<Self> {
        let lua = Lua::new();
        lua.set_compiler(Compiler::new().set_optimization_level(OPT_LEVEL));
        let globals = lua.globals();
        for name in REMOVED_GLOBALS {
            globals.raw_set(*name, Value::Nil)?;
        }
        install_seeded_random(&lua, seed)?;

        let actions: Rc<RefCell<Vec<i64>>> = Rc::default();
        let sink = actions.clone();
        globals.raw_set(
            "emit",
            lua.create_function(move |_, n: i64| {
                sink.borrow_mut().push(n);
                Ok(())
            })?,
        )?;
        if strict_pcall {
            install_strict_pcall(&lua)?;
        }

        lua.sandbox(true)?;

        let count = Rc::new(Cell::new(0u64));
        let limit = Rc::new(Cell::new(u64::MAX));
        let (c, l) = (count.clone(), limit.clone());
        lua.set_interrupt(move |_| {
            let n = c.get() + 1;
            c.set(n);
            if n > l.get() {
                return Err(Error::runtime(BUDGET_MESSAGE));
            }
            Ok(VmState::Continue)
        });
        if memory_cap > 0 {
            lua.set_memory_limit(memory_cap)?;
        }
        Ok(Self {
            lua,
            count,
            limit,
            actions,
        })
    }

    /// Runs a chunk under `budget` interrupts. Returns the result and the interrupt count.
    ///
    /// The chunk is always loaded as **text**: mlua auto-detects Luau bytecode in
    /// `Lua::load`, so without `ChunkMode::Text` a "script" made of bytecode would run
    /// unverified (`tests/sandbox.rs`).
    pub fn exec(&self, src: impl AsRef<[u8]>, budget: u64) -> (Result<()>, u64) {
        self.begin(budget);
        let r = self
            .lua
            .load(src.as_ref())
            .set_name("=script")
            .set_mode(mlua::chunk::ChunkMode::Text)
            .exec();
        (r, self.count.get())
    }

    /// Calls `f` as one callback under `budget`. On error the callback's actions are
    /// dropped (M3b contract 1: partial output of an overrun is discarded).
    pub fn call(&self, f: &Function, args: impl IntoLuaMulti, budget: u64) -> CallOutcome {
        self.begin(budget);
        let r = f.call::<()>(args);
        let interrupts = self.count.get();
        let actions = std::mem::take(&mut *self.actions.borrow_mut());
        match r {
            Ok(()) => CallOutcome {
                ok: true,
                error: None,
                interrupts,
                actions,
            },
            Err(e) => CallOutcome {
                ok: false,
                error: Some(e.to_string()),
                interrupts,
                actions: Vec::new(),
            },
        }
    }

    fn begin(&self, budget: u64) {
        self.count.set(0);
        self.limit.set(budget);
        self.actions.borrow_mut().clear();
    }

    pub fn interrupts(&self) -> u64 {
        self.count.get()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallOutcome {
    pub ok: bool,
    pub error: Option<String>,
    pub interrupts: u64,
    pub actions: Vec<i64>,
}

/// Replaces `math.random`/`math.randomseed` with a host generator (SplitMix64) seeded per
/// render. Must run before `sandbox(true)` (library tables become read-only).
pub fn install_seeded_random(lua: &Lua, seed: u64) -> Result<()> {
    let state = Rc::new(Cell::new(seed));
    let math: mlua::Table = lua.globals().get("math")?;
    let s = state.clone();
    math.raw_set(
        "random",
        lua.create_function(move |_, (a, b): (Option<i64>, Option<i64>)| {
            let x = splitmix(&s);
            let v = match (a, b) {
                (None, _) => Value::Number((x >> 11) as f64 / (1u64 << 53) as f64),
                (Some(m), None) => Value::Integer(1 + (x % m.max(1) as u64) as i64),
                (Some(lo), Some(hi)) => {
                    let span = (hi - lo + 1).max(1) as u64;
                    Value::Integer(lo + (x % span) as i64)
                }
            };
            Ok(v)
        })?,
    )?;
    // Scripts may not reseed: the seed belongs to the render.
    math.raw_set("randomseed", Value::Nil)?;
    Ok(())
}

/// Luau's `pcall` catches "not enough memory" like any error, so a script could swallow
/// the cap and carry on (`tests/memory.rs` shows it). This host `pcall` passes ordinary
/// errors back to the script as `false, message` but re-raises memory errors and the
/// budget error. `xpcall` is removed for the same reason. Must run before `sandbox(true)`.
///
/// **Not on by default, and not recommended**, because the spike found it does not close
/// the hole and it costs a feature:
/// - `coroutine.resume` is a second protected call that also returns
///   `false, "not enough memory"`;
/// - it would also have to cover any later protected call the host adds.
///
/// (A yield inside the host `pcall` does work with mlua 0.12.3: `tests/threading.rs`.)
///
/// Swallowing is harmless anyway: the refused allocation never happens (the cap holds),
/// and the budget error is sticky (every later interrupt raises it again).
pub fn install_strict_pcall(lua: &Lua) -> Result<()> {
    let globals = lua.globals();
    globals.raw_set(
        "pcall",
        lua.create_function(|lua, (f, args): (Function, mlua::MultiValue)| match f
            .call::<mlua::MultiValue>(args)
        {
            Ok(mut vals) => {
                vals.push_front(Value::Boolean(true));
                Ok(vals)
            }
            Err(e) if is_fatal(&e) => Err(e),
            Err(e) => {
                let msg = lua.create_string(e.to_string())?;
                Ok(mlua::MultiValue::from_vec(vec![
                    Value::Boolean(false),
                    Value::String(msg),
                ]))
            }
        })?,
    )?;
    globals.raw_set("xpcall", Value::Nil)?;
    Ok(())
}

/// A memory error or the budget error, however deeply wrapped by callbacks.
pub fn is_fatal(e: &Error) -> bool {
    match e {
        Error::MemoryError(_) => true,
        Error::RuntimeError(m) => m.contains(BUDGET_MESSAGE),
        Error::CallbackError { cause, .. } => is_fatal(cause),
        Error::WithContext { cause, .. } => is_fatal(cause),
        _ => e.to_string().contains(BUDGET_MESSAGE),
    }
}

fn splitmix(s: &Cell<u64>) -> u64 {
    let mut z = s.get().wrapping_add(0x9E37_79B9_7F4A_7C15);
    s.set(z);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A plain `Lua::new()` with only `sandbox(true)`, to show what the defaults leave open.
pub fn default_sandbox() -> Result<Lua> {
    let lua = Lua::new();
    lua.sandbox(true)?;
    Ok(lua)
}

/// Counts interrupts for one chunk at a given optimisation level (no budget).
pub fn count_interrupts(src: &str, opt_level: u8) -> Result<u64> {
    let lua = Lua::new();
    lua.set_compiler(Compiler::new().set_optimization_level(opt_level));
    let globals = lua.globals();
    globals.raw_set("emit", lua.create_function(|_, _: Value| Ok(()))?)?;
    lua.sandbox(true)?;
    let count = Rc::new(Cell::new(0u64));
    let c = count.clone();
    lua.set_interrupt(move |_| {
        c.set(c.get() + 1);
        Ok(VmState::Continue)
    });
    lua.load(src).exec()?;
    Ok(count.get())
}

/// A ~200-line script of the kind M3b expects (note, release, controller handlers with
/// helpers), generated so its size is exact. Used by the cost probe.
pub fn script_200_lines() -> String {
    let mut s = String::new();
    s.push_str("local held = {}\nlocal rr = 0\nlocal legato = true\n");
    let mut lines = 3;
    let mut i = 0;
    while lines < 190 {
        s.push_str(&format!(
            "local function helper{i}(note, vel)\n  local v = vel * 0.5 + {i}\n  if note > 60 then v = v + 1 else v = v - 1 end\n  for k = 1, 3 do v = v + k end\n  held[note] = v\n  return math.floor(v)\nend\n"
        ));
        lines += 7;
        i += 1;
    }
    s.push_str(
        "function on_note(note, vel)\n  rr = (rr + 1) % 4\n  emit(helper0(note, vel) + rr)\nend\n",
    );
    s.push_str("function on_release(note)\n  held[note] = nil\nend\n");
    s.push_str("function on_cc(cc, value)\n  if cc == 64 then legato = value >= 64 end\nend\n");
    s
}
