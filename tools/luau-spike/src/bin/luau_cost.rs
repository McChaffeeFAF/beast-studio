//! Cost probe (run in release): load a 200-line script, and a minimal callback.
//! `cargo run --release -p luau-spike --bin luau-cost`

use std::time::Instant;

use luau_spike::{Sandbox, script_200_lines};

fn main() {
    let src = script_200_lines();
    println!("script: {} lines, {} bytes", src.lines().count(), src.len());

    // Load = compile + load + run the top level (defines the functions), fresh state each time.
    let runs = 200;
    let mut best = f64::MAX;
    let mut total = 0.0;
    for _ in 0..runs {
        let sb = Sandbox::new(8 << 20, 1).unwrap();
        let t = Instant::now();
        sb.exec(&src, u64::MAX).0.unwrap();
        let us = t.elapsed().as_secs_f64() * 1e6;
        best = best.min(us);
        total += us;
    }
    println!(
        "load 200-line script: best {best:.1} us, mean {:.1} us",
        total / runs as f64
    );

    let t = Instant::now();
    for _ in 0..runs {
        let _ = Sandbox::new(8 << 20, 1).unwrap();
    }
    println!(
        "new sandboxed state: mean {:.1} us",
        t.elapsed().as_secs_f64() * 1e6 / runs as f64
    );

    let sb = Sandbox::new(8 << 20, 1).unwrap();
    sb.exec(
        "function noop() end function on_note(n, v) emit(n + v) end",
        u64::MAX,
    )
    .0
    .unwrap();
    let noop: mlua::Function = sb.lua.globals().get("noop").unwrap();
    let on_note: mlua::Function = sb.lua.globals().get("on_note").unwrap();
    let n = 200_000;
    for (name, f) in [("noop()", &noop), ("on_note(n, v) -> emit", &on_note)] {
        let t = Instant::now();
        for i in 0..n {
            let out = sb.call(f, (60 + (i % 12), 100), 10_000);
            std::hint::black_box(out);
        }
        println!(
            "callback {name}: {:.0} ns per call (with budget reset and action drain)",
            t.elapsed().as_secs_f64() * 1e9 / n as f64
        );
    }
    // Lift the budget for the bare calls (the interrupt still counts).
    sb.exec("", u64::MAX).0.unwrap();
    let t = Instant::now();
    for i in 0..n {
        let r: () = noop.call(i).unwrap();
        std::hint::black_box(r);
    }
    println!(
        "bare Function::call noop: {:.0} ns per call",
        t.elapsed().as_secs_f64() * 1e9 / n as f64
    );
    let on_note_200: mlua::Function = {
        let sb2 = &sb;
        sb2.exec(&src, u64::MAX).0.unwrap();
        sb2.lua.globals().get("on_note").unwrap()
    };
    let t = Instant::now();
    for i in 0..n {
        std::hint::black_box(sb.call(&on_note_200, (60 + (i % 12), 100), 10_000));
    }
    println!(
        "callback on_note of the 200-line script: {:.0} ns per call",
        t.elapsed().as_secs_f64() * 1e9 / n as f64
    );
}
