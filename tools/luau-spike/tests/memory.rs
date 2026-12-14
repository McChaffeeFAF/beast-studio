//! Proof 3: a memory cap stops an allocating script with a catchable error.
#![cfg(feature = "luau")]

use luau_spike::Sandbox;

const CAP: usize = 4 * 1024 * 1024;

#[test]
fn unbounded_table_growth_is_stopped_and_the_host_survives() {
    let sb = Sandbox::new(CAP, 1).unwrap();
    let (r, _) = sb.exec(
        "local t = {} local i = 0 while true do i += 1 t[i] = {i, i, i} end",
        u64::MAX,
    );
    let e = r.unwrap_err();
    assert!(matches!(e, mlua::Error::MemoryError(_)), "{e:?}");
    // The garbage from the failed chunk is collectable and the state still runs scripts.
    sb.lua.gc_collect().unwrap();
    assert!(sb.lua.used_memory() < CAP);
    sb.exec(
        "local t = {} for i = 1, 1000 do t[i] = i end emit(#t)",
        u64::MAX,
    )
    .0
    .unwrap();
    assert_eq!(sb.actions.borrow().last(), Some(&1000));
}

#[test]
fn one_huge_string_is_refused() {
    let sb = Sandbox::new(CAP, 1).unwrap();
    let (r, n) = sb.exec("local s = string.rep('x', 64 * 1024 * 1024)", u64::MAX);
    assert!(matches!(r.unwrap_err(), mlua::Error::MemoryError(_)));
    // A single builtin call: the budget alone could not have stopped it.
    assert!(n <= 2, "{n}");
}

#[test]
fn string_doubling_is_refused() {
    let sb = Sandbox::new(CAP, 1).unwrap();
    let (r, _) = sb.exec("local s = 'x' while true do s = s .. s end", u64::MAX);
    assert!(matches!(r.unwrap_err(), mlua::Error::MemoryError(_)));
}

#[test]
fn luau_pcall_swallows_a_memory_error() {
    // Plain Luau: pcall catches "not enough memory" and the script carries on.
    let lua = mlua::Lua::new();
    lua.sandbox(true).unwrap();
    lua.set_memory_limit(CAP).unwrap();
    let (ok, msg): (bool, String) = lua
        .load(
            "local ok, err = pcall(function() local s = string.rep('x', 64 * 1024 * 1024) end)
             return ok, tostring(err)",
        )
        .eval()
        .unwrap();
    assert!(!ok);
    assert!(msg.contains("not enough memory"), "{msg}");
}

#[test]
fn the_host_pcall_re_raises_memory_errors() {
    let sb = Sandbox::with_options(CAP, 1, true).unwrap();
    let (r, _) = sb.exec(
        "local ok, err = pcall(function() local s = string.rep('x', 64 * 1024 * 1024) end)
         emit(1)",
        u64::MAX,
    );
    let e = r.unwrap_err();
    assert!(luau_spike::is_fatal(&e), "{e:?}");
    assert!(sb.actions.borrow().is_empty());
    // Ordinary errors still come back to the script.
    sb.exec(
        "local ok, err = pcall(error, 'plain') assert(not ok) emit(2)",
        u64::MAX,
    )
    .0
    .unwrap();
    assert_eq!(sb.actions.borrow().last(), Some(&2));
    sb.exec("assert(xpcall == nil)", u64::MAX).0.unwrap();
}

#[test]
fn coroutine_resume_also_catches_a_memory_error() {
    // coroutine.resume is a second protected call besides pcall, so even the strict host
    // pcall does not route every memory error to the host.
    let sb = Sandbox::with_options(CAP, 1, true).unwrap();
    let (r, _) = sb.exec(
        "local co = coroutine.create(function() local s = string.rep('x', 64 * 1024 * 1024) end)
         local ok, err = coroutine.resume(co)
         emit(ok and 1 or 0)
         emit(string.find(tostring(err), 'not enough memory') and 1 or 0)",
        u64::MAX,
    );
    println!("coroutine.resume: {r:?} actions {:?}", sb.actions.borrow());
    r.unwrap();
    assert_eq!(*sb.actions.borrow(), vec![0, 1]);
    // The cap still held: the allocation was refused, and the state is still capped.
    assert!(sb.lua.used_memory() < CAP);
}
