//! Proof 1: the sandbox. Each escape is tried by a script; the result is asserted.
#![cfg(feature = "luau")]

use luau_spike::{Sandbox, default_sandbox};

fn hardened() -> Sandbox {
    Sandbox::new(0, 1).unwrap()
}

fn ok(sb: &Sandbox, src: &str) {
    let (r, _) = sb.exec(src, u64::MAX);
    r.unwrap_or_else(|e| panic!("script failed: {e}\n{src}"));
}

fn fails(sb: &Sandbox, src: &str) -> String {
    let (r, _) = sb.exec(src, u64::MAX);
    r.expect_err("script should fail").to_string()
}

#[test]
fn sandbox_mode_is_on_libraries_and_metatables_are_read_only() {
    let sb = hardened();
    for src in [
        "string.upper = nil",
        "math.pi = 3",
        "rawset(table, 'insert', print)",
        "getmetatable('').__index = {}",
        "setmetatable(string, {})",
    ] {
        let e = fails(&sb, src);
        assert!(
            e.contains("readonly") || e.contains("protected"),
            "{src}: {e}"
        );
    }
    // Globals a script sets live in its own proxy table, not the shared one.
    ok(&sb, "answer = 42; assert(answer == 42)");
    assert_eq!(
        sb.lua.globals().get::<Option<i64>>("answer").unwrap(),
        Some(42)
    );
}

#[test]
fn io_is_absent() {
    ok(&hardened(), "assert(io == nil)");
    default_sandbox()
        .unwrap()
        .load("assert(io == nil)")
        .exec()
        .unwrap();
}

#[test]
fn os_is_harmless_by_default_and_removed_by_the_host() {
    // Luau's os has no execute/remove/rename/getenv/exit/tmpname; only clocks.
    default_sandbox()
        .unwrap()
        .load(
            "assert(os.execute == nil and os.remove == nil and os.rename == nil)
             assert(os.getenv == nil and os.exit == nil and os.tmpname == nil)
             assert(type(os.clock) == 'function' and type(os.time) == 'function')",
        )
        .exec()
        .unwrap();
    // The host removes it: wall clocks break determinism.
    ok(&hardened(), "assert(os == nil)");
}

#[test]
fn default_require_reads_host_files_so_the_host_must_remove_it() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("secret.luau"),
        "return 'host file contents'",
    )
    .unwrap();
    // A script loaded under a file chunk name (`@path`) resolves `require` beside it.
    std::fs::write(dir.path().join("main.luau"), "").unwrap();
    let chunk_name = format!("@{}", dir.path().join("main.luau").display());

    // mlua's default `require` (FsRequirer) survives `sandbox(true)` and reads the file.
    let lua = default_sandbox().unwrap();
    let got: String = lua
        .load("return require('./secret')")
        .set_name(&chunk_name)
        .eval()
        .unwrap();
    assert_eq!(got, "host file contents");

    // The hardened host removed it before the sandbox went on.
    let sb = hardened();
    let e = sb
        .lua
        .load("return require('./secret')")
        .set_name(&chunk_name)
        .exec()
        .unwrap_err()
        .to_string();
    assert!(e.contains("nil"), "{e}");
}

#[test]
fn bytecode_cannot_be_loaded_from_a_script() {
    // Luau has no `load`; mlua's `loadstring` compiles text only.
    let lua = default_sandbox().unwrap();
    // Real Luau bytecode, compiled by the host and handed to the script as a string.
    let bytecode = mlua::chunk::Compiler::new()
        .compile("return 'ran bytecode'")
        .unwrap();
    lua.globals()
        .set("bc", lua.create_string(&bytecode).unwrap())
        .unwrap();
    lua.load(
        "assert(load == nil and dofile == nil and loadfile == nil and string.dump == nil)
         local ok, f = pcall(loadstring, bc)
         assert(not ok, 'loadstring accepted bytecode')",
    )
    .exec()
    .unwrap();
    ok(
        &hardened(),
        "assert(load == nil and loadstring == nil and dofile == nil and loadfile == nil)
         assert(string.dump == nil)",
    );
}

#[test]
fn debug_library_has_no_escape_functions() {
    ok(
        &hardened(),
        "assert(debug.getregistry == nil and debug.sethook == nil and debug.getlocal == nil)
         assert(debug.setlocal == nil and debug.getupvalue == nil and debug.setupvalue == nil)
         assert(debug.setmetatable == nil and debug.getmetatable == nil)
         assert(type(debug.traceback) == 'function' and type(debug.info) == 'function')",
    );
}

#[test]
fn getfenv_setfenv_are_harmless_by_default_and_removed_by_the_host() {
    let lua = default_sandbox().unwrap();
    // The environment a script can reach is its own proxy; the shared libraries stay frozen.
    lua.load(
        "local env = getfenv(1)
         assert(not pcall(function() env.string.upper = nil end))
         assert(not pcall(setfenv, string.len, {}))
         setfenv(1, { assert = assert })
         assert(print == nil)",
    )
    .exec()
    .unwrap();
    ok(&hardened(), "assert(getfenv == nil and setfenv == nil)");
}

#[test]
fn collectgarbage_options_that_change_the_collector_are_refused() {
    let lua = default_sandbox().unwrap();
    for opt in ["collect", "stop", "restart", "step", "isrunning"] {
        let src = format!("collectgarbage('{opt}')");
        assert!(lua.load(&src).exec().is_err(), "{opt} should fail");
    }
    lua.load("assert(type(collectgarbage('count')) == 'number')")
        .exec()
        .unwrap();
    ok(&hardened(), "assert(collectgarbage == nil)");
}

#[test]
fn a_script_cannot_reach_host_files_by_any_route() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("victim.txt");
    std::fs::write(&target, "keep me").unwrap();
    let path = target.display().to_string().replace('\\', "/");
    let sb = hardened();
    let src = format!(
        r#"
        local p = "{path}"
        local tries = {{
            function() return io.open(p, "w") end,
            function() return os.remove(p) end,
            function() return require(p) end,
            function() return loadstring("return 1") end,
            function() return dofile(p) end,
            function() return loadfile(p) end,
            function() return getfenv(0) end,
        }}
        for i, f in ipairs(tries) do
            local ok = pcall(f)
            assert(not ok, "route " .. i .. " succeeded")
        end
        "#
    );
    ok(&sb, &src);
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep me");
}

#[test]
fn the_host_load_path_auto_detects_bytecode_unless_forced_to_text() {
    let bytecode = mlua::chunk::Compiler::new().compile("emit(7)").unwrap();
    // mlua's `Lua::load` runs Luau bytecode when it sees it (luaL_isbytecode).
    let lua = default_sandbox().unwrap();
    lua.globals()
        .set("emit", lua.create_function(|_, _: i64| Ok(())).unwrap())
        .unwrap();
    lua.load(&bytecode[..]).exec().unwrap();
    // The hardened host forces text mode, so the same bytes are refused.
    let sb = hardened();
    let (r, _) = sb.exec(&bytecode, u64::MAX);
    assert!(r.is_err());
    assert!(sb.actions.borrow().is_empty());
}
