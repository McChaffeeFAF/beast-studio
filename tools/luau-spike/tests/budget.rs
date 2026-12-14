//! Proof 2: a deterministic budget from Luau's interrupt hook.
//!
//! Where Luau 0.748 (`VM/src/lvmexecute.cpp`) calls the interrupt: on `CALL`, `CALLFB`,
//! `RETURN`, `FORNLOOP` (numeric `for` back-edge), `FORGLOOP` (generic `for` back-edge),
//! `JUMPBACK` (`while`/`repeat` back-edge), `JUMPX` (long jumps) and `FASTPCALL`, plus once
//! per step of string pattern matching (`lstrlib.cpp`, `match`). It also calls it from the
//! garbage collector with a non-negative `gc` argument, which mlua ignores. So the count is
//! "calls + returns + loop iterations (+ pattern steps)", not instructions: straight-line
//! code costs nothing, and a builtin taken by the FASTCALL path (`math.floor`, `type`, ...)
//! costs nothing either. The exact numbers below are asserted so that a debug run, a
//! release run and each CI OS must all agree.
#![cfg(feature = "luau")]

use luau_spike::{BUDGET_MESSAGE, OPT_LEVEL, Sandbox, count_interrupts};

fn at(src: &str) -> u64 {
    count_interrupts(src, OPT_LEVEL).unwrap()
}

#[test]
fn where_the_interrupt_fires() {
    // The chunk's own RETURN.
    assert_eq!(at(""), 1, "empty chunk");
    // 1000 straight-line statements: still only the RETURN.
    let straight: String = (0..1000)
        .map(|i| format!("local a{i} = {i} * 2\n"))
        .collect();
    // (Luau limits a function to 200 locals; use a global table instead.)
    let straight = straight.replace("local a", "_G_a");
    let straight = format!("local t = {{}}\n{}", straight.replace("_G_a", "t.a"));
    assert_eq!(at(&straight), 1, "straight-line code");
    // Numeric for: one per iteration (FORNLOOP) + RETURN.
    assert_eq!(at("for i = 1, 100 do end"), 101, "numeric for x100");
    // while: one per back-edge (JUMPBACK).
    assert_eq!(
        at("local i = 0 while i < 100 do i += 1 end"),
        101,
        "while x100"
    );
    // A Lua function call costs CALL + RETURN.
    assert_eq!(
        at("local function f() end for i = 1, 100 do f() end"),
        301,
        "call x100"
    );
    // A C function through the host (emit is not a FASTCALL builtin): CALL only.
    assert_eq!(at("for i = 1, 100 do emit(i) end"), 201, "host call x100");
    // FASTCALL builtins cost nothing.
    assert_eq!(
        at("local x = 0 for i = 1, 100 do x = math.floor(i / 3) + math.abs(-i) end"),
        101,
        "fastcall builtins x100"
    );
    // Generic for over ipairs: one per iteration (FORGLOOP) + the ipairs call.
    assert_eq!(
        at("local t = {1,2,3,4,5,6,7,8,9,10} for _, v in ipairs(t) do end"),
        13,
        "ipairs x10"
    );
    // Pattern matching: interrupts scale with the subject, not with Lua instructions.
    assert_eq!(
        at("local s = string.rep('a', 100) local n = select(2, s:gsub('a', 'b'))"),
        PATTERN_100,
        "gsub over 100 chars"
    );
}

/// Measured on Windows (debug and release); CI must agree on Linux and macOS.
const PATTERN_100: u64 = 105;

#[test]
fn the_optimisation_level_changes_the_count_so_it_is_pinned() {
    let src = "local function f(x) return x + 1 end local y = 0 for i = 1, 100 do y = f(y) end";
    let o0 = count_interrupts(src, 0).unwrap();
    let o1 = count_interrupts(src, 1).unwrap();
    let o2 = count_interrupts(src, 2).unwrap();
    println!("opt levels: O0={o0} O1={o1} O2={o2}");
    assert_eq!((o0, o1, o2), OPT_COUNTS);
}

const OPT_COUNTS: (u64, u64, u64) = (301, 301, 101);

#[test]
fn an_endless_loop_is_stopped_at_the_same_point_every_run() {
    let sb = Sandbox::new(0, 7).unwrap();
    sb.exec(
        "function runaway() local i = 0 while true do i += 1 emit(i) end end",
        u64::MAX,
    )
    .0
    .unwrap();
    let f: mlua::Function = sb.lua.globals().get("runaway").unwrap();
    let mut seen = Vec::new();
    for _ in 0..5 {
        let out = sb.call(&f, (), 10_000);
        assert!(!out.ok);
        assert!(out.error.as_deref().unwrap().contains(BUDGET_MESSAGE));
        // The partial output is dropped.
        assert!(out.actions.is_empty());
        seen.push(out.interrupts);
    }
    // Stopped on the first interrupt past the budget, every time.
    assert!(seen.iter().all(|&n| n == 10_001), "{seen:?}");
    // The host survives and the state is reusable.
    sb.exec("emit(1)", 100).0.unwrap();
}

#[test]
fn the_stopping_point_is_the_same_inside_the_script() {
    // How far the script got before the stop is also identical: count emits with no drop.
    let src = "local i = 0 while true do i += 1 emit(i) end";
    let mut last = Vec::new();
    for _ in 0..3 {
        let sb = Sandbox::new(0, 7).unwrap();
        let (r, n) = sb.exec(src, 5_000);
        assert!(r.is_err());
        assert_eq!(n, 5_001);
        last.push(sb.actions.borrow().last().copied());
    }
    assert!(last.windows(2).all(|w| w[0] == w[1]), "{last:?}");
    assert_eq!(last[0], Some(LAST_EMIT));
}

/// Two interrupts per iteration (CALL to emit, JUMPBACK): the 5001st interrupt is the
/// CALL of iteration 2501, before emit runs.
const LAST_EMIT: i64 = 2500;

#[test]
fn a_realistic_callback_costs_the_same_every_run() {
    let src = r#"
        local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
        local t = {}
        for i = 1, 200 do t[i] = (i * 7919) % 101 end
        table.sort(t, function(a, b) return a > b end)
        local s = string.format("%d-%d-%d", t[1], t[2], fib(15))
        local words = 0
        for w in ("legato humanize strum chord round robin"):gmatch("%a+") do words += 1 end
        emit(#s + words)
    "#;
    let mut counts = Vec::new();
    for _ in 0..5 {
        let sb = Sandbox::new(0, 3).unwrap();
        let (r, n) = sb.exec(src, u64::MAX);
        r.unwrap();
        counts.push(n);
    }
    println!("realistic callback: {} interrupts", counts[0]);
    assert!(counts.windows(2).all(|w| w[0] == w[1]), "{counts:?}");
    assert_eq!(counts[0], REALISTIC);
}

const REALISTIC: u64 = 5681;

#[test]
fn pcall_cannot_swallow_the_budget_even_in_plain_luau() {
    // Plain Luau pcall, no host pcall: once over budget every later interrupt raises
    // again, so the outer loop's back-edge stops the script outside the pcall.
    use std::cell::Cell;
    use std::rc::Rc;
    let lua = mlua::Lua::new();
    lua.sandbox(true).unwrap();
    let count = Rc::new(Cell::new(0u64));
    let c = count.clone();
    lua.set_interrupt(move |_| {
        c.set(c.get() + 1);
        if c.get() > 1000 {
            return Err(mlua::Error::runtime(BUDGET_MESSAGE));
        }
        Ok(mlua::VmState::Continue)
    });
    let r = lua
        .load("while true do pcall(function() while true do end end) end")
        .exec();
    assert!(r.unwrap_err().to_string().contains(BUDGET_MESSAGE));
    assert!(count.get() <= 1003, "{}", count.get());
}
