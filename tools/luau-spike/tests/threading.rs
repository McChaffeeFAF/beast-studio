//! Proof 4: a Lua state lives on a dedicated script thread; the host sends events and
//! gets actions back. No `send` feature: the state is created, used and dropped on the
//! script thread, and only plain data crosses threads.
#![cfg(feature = "luau")]

use std::sync::mpsc;
use std::thread;

use luau_spike::Sandbox;

enum Event {
    Note { at: u64, note: i64, vel: i64 },
    Release { at: u64, note: i64 },
    Stop,
}

#[derive(Debug, PartialEq)]
struct Action {
    at: u64,
    values: Vec<i64>,
}

const SCRIPT: &str = r#"
    function on_note(note, vel)
        emit(note) emit(vel)
        emit(note + 7) emit(math.random(1, 10))   -- a harmony note and a humanize offset
    end
    function on_release(note) emit(-note) end
"#;

fn run_script_thread(seed: u64, events: Vec<Event>) -> Vec<Action> {
    let (tx_ev, rx_ev) = mpsc::sync_channel::<Event>(64);
    let (tx_act, rx_act) = mpsc::sync_channel::<Action>(64);
    let worker = thread::Builder::new()
        .name("script".into())
        .spawn(move || {
            let sb = Sandbox::new(1 << 20, seed).unwrap();
            sb.exec(SCRIPT, u64::MAX).0.unwrap();
            let on_note: mlua::Function = sb.lua.globals().get("on_note").unwrap();
            let on_release: mlua::Function = sb.lua.globals().get("on_release").unwrap();
            while let Ok(ev) = rx_ev.recv() {
                let (at, out) = match ev {
                    Event::Note { at, note, vel } => (at, sb.call(&on_note, (note, vel), 10_000)),
                    Event::Release { at, note } => (at, sb.call(&on_release, note, 10_000)),
                    Event::Stop => break,
                };
                tx_act
                    .send(Action {
                        at,
                        values: out.actions,
                    })
                    .unwrap();
            }
        })
        .unwrap();
    let n = events.len() - 1;
    for ev in events {
        tx_ev.send(ev).unwrap();
    }
    let got: Vec<Action> = (0..n).map(|_| rx_act.recv().unwrap()).collect();
    worker.join().unwrap();
    got
}

fn events() -> Vec<Event> {
    vec![
        Event::Note {
            at: 0,
            note: 60,
            vel: 100,
        },
        Event::Note {
            at: 480,
            note: 64,
            vel: 90,
        },
        Event::Release { at: 960, note: 60 },
        Event::Stop,
    ]
}

#[test]
fn script_thread_round_trip() {
    let got = run_script_thread(42, events());
    assert_eq!(got.len(), 3);
    assert_eq!(got[0].at, 0);
    assert_eq!(&got[0].values[..3], &[60, 100, 67]);
    assert_eq!(got[2].values, vec![-60]);
    // Same seed, same thread protocol: identical output.
    assert_eq!(got, run_script_thread(42, events()));
}

// `Lua` is not `Send` without mlua's `send` feature (a compile-time fact). The design above
// never moves it: it is created, used and dropped on the script thread.

#[test]
fn a_yield_crosses_both_pcalls_and_resumes_correctly() {
    // If T3 implements `wait` as a coroutine yield, it must work inside pcall, including
    // a host-implemented (Rust) pcall. Measured: it does, with mlua 0.12.3 + Luau 0.748.
    let src = "local co = coroutine.create(function()
                   local ok = pcall(function() coroutine.yield(1) emit(2) end)
                   emit(ok and 3 or 4)
               end)
               local _, v = coroutine.resume(co)
               emit(10 + (v or 0))
               emit(coroutine.status(co) == 'suspended' and 20 or 21)
               local ok2 = coroutine.resume(co)
               emit(ok2 and 30 or 31)
               emit(coroutine.status(co) == 'dead' and 40 or 41)";
    for strict in [false, true] {
        let sb = Sandbox::with_options(1 << 20, 1, strict).unwrap();
        sb.exec(src, u64::MAX).0.unwrap();
        assert_eq!(
            *sb.actions.borrow(),
            vec![11, 20, 2, 3, 30, 40],
            "strict pcall = {strict}"
        );
    }
}
