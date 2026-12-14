//! The hardened sandbox's global names, snapshotted, and the ones that leak host details.
#![cfg(feature = "luau")]

use luau_spike::Sandbox;

fn names(sb: &Sandbox, src: &str) -> String {
    sb.lua.load(src).eval::<String>().unwrap()
}

#[test]
fn global_names_snapshot() {
    let sb = Sandbox::new(0, 1).unwrap();
    // The proxy's __index reaches the real globals; walk those.
    let got = names(
        &sb,
        r#"
        local g = getmetatable(_G) and getmetatable(_G).__index or _G
        local out = {}
        for k in pairs(g) do out[#out + 1] = tostring(k) end
        table.sort(out)
        return table.concat(out, " ")
        "#,
    );
    println!("globals: {got}");
    assert_eq!(got, GLOBALS);
}

/// Luau 0.748 through mlua 0.12.3, after `REMOVED_GLOBALS`; `emit` is the spike's host
/// function. Anything new here after a Luau upgrade needs a sandbox review.
const GLOBALS: &str = "_G _VERSION assert bit32 buffer coroutine debug emit error getmetatable ipairs math newproxy next pairs pcall rawequal rawget rawlen rawset select setmetatable string table tonumber tostring type typeof unpack utf8 vector xpcall";

#[test]
fn address_and_heap_leaks() {
    let sb = Sandbox::new(0, 1).unwrap();
    let got = names(
        &sb,
        r#"
        local out = {}
        out[#out + 1] = "print=" .. tostring(print)
        out[#out + 1] = "gcinfo=" .. tostring(gcinfo)
        out[#out + 1] = "tostring_table=" .. tostring({})
        out[#out + 1] = "tostring_fn=" .. tostring(ipairs)
        return table.concat(out, " ")
        "#,
    );
    println!("leaks: {got}");
    // print and gcinfo are removed by the host.
    assert!(got.starts_with("print=nil gcinfo=nil "), "{got}");
    // tostring of a table or function still shows its address: not deterministic, so
    // anything a script logs this way must not be part of the oracle (or T3 wraps
    // tostring to print a stable name).
    assert!(got.contains("tostring_table=table: 0x"), "{got}");
}
