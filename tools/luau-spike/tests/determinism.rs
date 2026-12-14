//! Proof 5: the same script, inputs and seed give the same outputs.
#![cfg(feature = "luau")]

use luau_spike::Sandbox;

fn run(src: &str, seed: u64) -> String {
    let sb = Sandbox::new(1 << 22, seed).unwrap();
    sb.lua.load(src).eval::<String>().unwrap()
}

#[test]
fn same_script_same_seed_same_output() {
    let src = r#"
        local out = {}
        for i = 1, 20 do
            local humanize = math.random(-5, 5)
            local vel = math.floor(100 * (0.9 + 0.2 * math.random()))
            out[#out + 1] = humanize .. ":" .. vel
        end
        return table.concat(out, ",")
    "#;
    let a = run(src, 1234);
    for _ in 0..5 {
        assert_eq!(a, run(src, 1234));
    }
    assert_ne!(a, run(src, 1235));
}

#[test]
fn math_random_is_the_host_generator_and_cannot_be_reseeded() {
    let src = "assert(math.randomseed == nil) return tostring(math.random(1, 1000000))";
    assert_eq!(run(src, 99), run(src, 99));
    // First draw for seed 99 from SplitMix64, computed on the host side.
    let mut z: u64 = 99u64.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    assert_eq!(run(src, 99), (1 + z % 1_000_000).to_string());
}

#[test]
fn float_formatting() {
    let got = run(
        r#"
        local vals = {0.1, 1/3, 2/3, 1e300, 1e-300, -0.0, 1/0, -1/0, 100, 2^53, 0.1 + 0.2, 440 * 2^(1/12)}
        local out = {}
        for _, v in ipairs(vals) do out[#out + 1] = tostring(v) end
        out[#out + 1] = tostring(0/0)
        out[#out + 1] = string.format("%.3f|%g|%.17g|%5.1f", 1/3, 1/3, 0.1, 2.25)
        return table.concat(out, " ")
        "#,
        1,
    );
    println!("float formatting: {got}");
    assert_eq!(got, FLOATS);
}

/// Measured on Windows; CI must agree on Linux and macOS (tostring is Luau's own shortest
/// round-trip printer; string.format goes through the C library's snprintf).
const FLOATS: &str = "0.1 0.3333333333333333 0.6666666666666666 1e+300 1e-300 -0 inf -inf 100 9007199254740992 0.30000000000000004 466.1637615180899 nan 0.333|0.333333|0.10000000000000001|  2.2";

#[test]
fn table_iteration_order() {
    let src = r#"
        local t = {}
        for _, k in ipairs({"vel", "note", "tune", "pan", "group", "cc64", "legato", "rr"}) do
            t[k] = #k
        end
        for i = 1, 5 do t[i] = i end
        t[100] = 100
        t[2.5] = 2.5
        local keys = {}
        for k in pairs(t) do keys[#keys + 1] = tostring(k) end
        return table.concat(keys, ",")
    "#;
    let a = run(src, 1);
    for _ in 0..5 {
        assert_eq!(a, run(src, 1));
    }
    println!("pairs order (string and number keys): {a}");
    assert_eq!(a, PAIRS);
}

const PAIRS: &str = "1,2,3,4,5,note,tune,group,pan,legato,rr,100,2.5,cc64,vel";

#[test]
fn table_keys_by_identity_iterate_in_address_order() {
    // Tables and functions as keys hash by address, so pairs order over them is NOT
    // guaranteed across runs or machines. Recorded, not asserted equal.
    let src = r#"
        local t, names = {}, {}
        for i = 1, 16 do local k = {} names[k] = i t[k] = true end
        local order = {}
        for k in pairs(t) do order[#order + 1] = names[k] end
        return table.concat(order, ",")
    "#;
    let runs: Vec<String> = (0..5).map(|_| run(src, 1)).collect();
    println!("pairs order (table keys): {runs:?}");
}
