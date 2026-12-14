//! Built twice in release, with and without the `luau` feature, to measure the binary size
//! the dependency adds: `cargo build --release -p luau-spike --bin size-probe [--no-default-features]`.

fn main() {
    let arg = std::env::args().nth(1).unwrap_or_else(|| "1 + 2".into());
    #[cfg(feature = "luau")]
    {
        let sb = luau_spike::Sandbox::new(1 << 20, 1).expect("sandbox");
        let v: f64 = sb.lua.load(format!("return {arg}")).eval().expect("eval");
        println!("{v}");
    }
    #[cfg(not(feature = "luau"))]
    println!("{}", arg.len());
}
