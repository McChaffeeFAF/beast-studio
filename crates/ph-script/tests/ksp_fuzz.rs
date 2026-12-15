//! A seeded fuzzer for the KSP engine (stable Rust, no cargo-fuzz): scripts from a small
//! grammar and mutations of the fixtures are compiled and, when they compile, played
//! against a random input with a small budget. Nothing may panic, hang or overflow the
//! stack, and a script must play the same twice.
//!
//! A short run is part of the normal tests. The CI job `ksp-fuzz` runs it longer:
//! `PH_KSP_FUZZ_CASES=200000 cargo test -p ph-script --release --test ksp_fuzz`. A failing case
//! prints its seed; `PH_KSP_FUZZ_SEED=<seed> PH_KSP_FUZZ_CASES=1` replays it.

use ph_script::host::Input;
use ph_script::ksp::KspEngine;
use ph_script::*;
use std::panic::{AssertUnwindSafe, catch_unwind};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.next() % 100 < pct
    }
}

fn fixtures() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ksp");
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "ksp"))
        .collect();
    v.sort();
    v.into_iter()
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect()
}

const INTS: &[&str] = &[
    "$a",
    "$b",
    "%arr[$a]",
    "%arr[3]",
    "$EVENT_NOTE",
    "$EVENT_VELOCITY",
    "$EVENT_ID",
    "%CC[1]",
    "$CC_NUM",
    "$ENGINE_UPTIME",
    "$NI_CALLBACK_ID",
    "%NOTE_DURATION[60]",
    "$ALL_EVENTS",
    "$ALL_GROUPS",
    "$MARK_3",
    "$k",
];
const LITS: &[&str] = &[
    "0",
    "1",
    "-1",
    "7",
    "127",
    "2147483647",
    "-2147483648",
    "0FFh",
    "60",
    "1000000",
    "-5",
];
const REALS: &[&str] = &["~r", "?ra[1]", "1.5", "-0.0", "3.0e2", "~NI_MATH_PI"];
const OPS: &[&str] = &["+", "-", "*", "/", "mod", ".and.", ".or.", ".xor."];
const CMPS: &[&str] = &["=", "#", "<", ">", "<=", ">="];

fn int_expr(r: &mut Rng, d: u32) -> String {
    if d == 0 || r.chance(35) {
        return if r.chance(50) {
            r.pick(INTS).into()
        } else {
            r.pick(LITS).into()
        };
    }
    match r.below(8) {
        0 => format!(
            "({} {} {})",
            int_expr(r, d - 1),
            r.pick(OPS),
            int_expr(r, d - 1)
        ),
        1 => format!("-{}", int_expr(r, d - 1)),
        2 => format!("random({}, {})", int_expr(r, d - 1), int_expr(r, d - 1)),
        3 => format!("int({})", real_expr(r, d - 1)),
        4 => format!("abs({})", int_expr(r, d - 1)),
        5 => format!("sh_left({}, {})", int_expr(r, d - 1), int_expr(r, d - 1)),
        6 => format!(
            "get_event_par($EVENT_ID, {})",
            r.pick(&[
                "$EVENT_PAR_0",
                "$EVENT_PAR_NOTE",
                "$EVENT_PAR_TUNE",
                "$EVENT_PAR_ZONE_ID",
                "77"
            ])
        ),
        _ => format!(
            "{} {} {}",
            int_expr(r, d - 1),
            r.pick(OPS),
            int_expr(r, d - 1)
        ),
    }
}

fn real_expr(r: &mut Rng, d: u32) -> String {
    if d == 0 || r.chance(40) {
        return r.pick(REALS).into();
    }
    match r.below(5) {
        0 => format!(
            "({} {} {})",
            real_expr(r, d - 1),
            r.pick(&["+", "-", "*", "/"]),
            real_expr(r, d - 1)
        ),
        1 => format!("real({})", int_expr(r, d - 1)),
        2 => format!(
            "{}({})",
            r.pick(&["sqrt", "log", "exp", "sin", "ceil", "round"]),
            real_expr(r, d - 1)
        ),
        3 => format!("pow({}, {})", real_expr(r, d - 1), real_expr(r, d - 1)),
        _ => format!("-{}", real_expr(r, d - 1)),
    }
}

fn cond(r: &mut Rng, d: u32) -> String {
    match r.below(4) {
        0 if d > 0 => format!("({} and {})", cond(r, d - 1), cond(r, d - 1)),
        1 if d > 0 => format!("not {}", cond(r, d - 1)),
        2 => format!(
            "in_range({}, {}, {})",
            int_expr(r, d),
            int_expr(r, d),
            int_expr(r, d)
        ),
        _ => format!("{} {} {}", int_expr(r, d), r.pick(CMPS), int_expr(r, d)),
    }
}

fn stmt(r: &mut Rng, d: u32, out: &mut Vec<String>, note: bool) {
    let pad = "    ".repeat(5 - d as usize);
    match r.below(if d == 0 { 14 } else { 18 }) {
        0 => out.push(format!("{pad}$a := {}", int_expr(r, 3))),
        1 => out.push(format!(
            "{pad}%arr[{}] := {}",
            int_expr(r, 2),
            int_expr(r, 2)
        )),
        2 => out.push(format!("{pad}~r := {}", real_expr(r, 3))),
        3 => out.push(format!("{pad}@s := @s & {} & \"x\"", int_expr(r, 2))),
        4 => out.push(format!("{pad}message({} & \" \" & ~r)", int_expr(r, 2))),
        5 => out.push(format!(
            "{pad}$k := play_note({}, {}, 0, {})",
            int_expr(r, 2),
            int_expr(r, 1),
            r.pick(&["-1", "0", "50000", "1"])
        )),
        6 => out.push(format!(
            "{pad}change_tune({}, {}, {})",
            r.pick(&["$EVENT_ID", "$k", "$ALL_EVENTS", "by_marks($MARK_1)"]),
            int_expr(r, 2),
            r.pick(&["0", "1", "2"])
        )),
        7 => out.push(format!(
            "{pad}wait({})",
            r.pick(&["1", "1000", "50000", "-3", "0", "$a"])
        )),
        8 => out.push(format!(
            "{pad}note_off({})",
            r.pick(&["$k", "$EVENT_ID", "$ALL_EVENTS", "$a"])
        )),
        9 if note => out.push(format!(
            "{pad}{}",
            r.pick(&[
                "ignore_event($EVENT_ID)",
                "change_note($EVENT_ID, $EVENT_NOTE + 1)",
                "disallow_group($ALL_GROUPS)",
                "allow_group(0)",
                "$p := $p + 1"
            ])
        )),
        10 => out.push(format!(
            "{pad}set_engine_par({}, {}, {}, -1, -1)",
            r.pick(&[
                "$ENGINE_PAR_VOLUME",
                "$ENGINE_PAR_TUNE",
                "$ENGINE_PAR_CUTOFF",
                "$ENGINE_PAR_FORMANT_TALK",
                "$a"
            ]),
            int_expr(r, 1),
            r.pick(&["-1", "0", "5"])
        )),
        11 => out.push(format!(
            "{pad}set_control_par(get_ui_id($Knob), {}, {})",
            r.pick(&[
                "$CONTROL_PAR_VALUE",
                "$CONTROL_PAR_DEFAULT_VALUE",
                "$CONTROL_PAR_PICTURE",
                "$a"
            ]),
            int_expr(r, 1)
        )),
        12 => out.push(format!(
            "{pad}{}",
            r.pick(&[
                "inc($a)",
                "dec(%arr[1])",
                "call helper",
                "exit",
                "set_event_mark($EVENT_ID, $MARK_1)",
                "$Knob := $a"
            ])
        )),
        13 => out.push(format!(
            "{pad}{}",
            r.pick(&[
                "load_array(%arr, 1)",
                "set_controller(1, 64)",
                "$b := $DURATION_QUARTER",
                "stop_wait($NI_CALLBACK_ID, 1)"
            ])
        )),
        14 => {
            out.push(format!("{pad}if ({})", cond(r, 2)));
            for _ in 0..r.below(3) + 1 {
                stmt(r, d - 1, out, note);
            }
            if r.chance(40) {
                out.push(format!("{pad}else"));
                stmt(r, d - 1, out, note);
            }
            out.push(format!("{pad}end if"));
        }
        15 => {
            out.push(format!("{pad}$b := 0"));
            out.push(format!(
                "{pad}while ($b < {})",
                r.pick(&["3", "10", "100000", "$a"])
            ));
            for _ in 0..r.below(3) + 1 {
                stmt(r, d - 1, out, note);
            }
            out.push(format!("{pad}    inc($b)"));
            if r.chance(20) {
                out.push(format!("{pad}    continue"));
            }
            out.push(format!("{pad}end while"));
        }
        16 => {
            out.push(format!("{pad}select ({})", int_expr(r, 1)));
            for c in 0..r.below(3) + 1 {
                out.push(format!("{pad}    case {} to {}", c * 10, c * 10 + 9));
                stmt(r, d - 1, out, note);
            }
            out.push(format!("{pad}end select"));
        }
        _ if d == 0 => out.push(format!("{pad}$b := $a")),
        _ => {
            out.push(format!("{pad}if ({})", cond(r, 1)));
            stmt(r, d - 1, out, note);
            out.push(format!("{pad}end if"));
        }
    }
}

fn generated(r: &mut Rng) -> String {
    let mut out = vec![
        "on init".to_string(),
        "    declare $a".into(),
        "    declare $b".into(),
        "    declare $k".into(),
        "    declare ~r".into(),
        "    declare @s".into(),
        "    declare %arr[8] := (1, 2, 3)".into(),
        "    declare ?ra[4]".into(),
        "    declare polyphonic $p".into(),
        "    declare ui_knob $Knob (0, 100, 1)".into(),
        "    make_persistent($Knob)".into(),
    ];
    for _ in 0..r.below(3) {
        stmt(r, 2, &mut out, false);
    }
    out.push("end on".into());
    out.push("function helper".into());
    let mut body = Vec::new();
    stmt(r, 2, &mut body, false);
    // no recursion
    out.extend(
        body.into_iter()
            .map(|l| l.replace("call helper", "inc($a)")),
    );
    out.push("end function".into());
    for cb in ["note", "release", "controller", "ui_control ($Knob)"] {
        if r.chance(70) {
            out.push(format!("on {cb}"));
            for _ in 0..r.below(5) + 1 {
                stmt(r, 4, &mut out, cb == "note");
            }
            out.push("end on".into());
        }
    }
    out.join("\n")
}

fn mutate(r: &mut Rng, src: &str) -> String {
    let mut lines: Vec<String> = src.lines().map(String::from).collect();
    for _ in 0..r.below(4) + 1 {
        if lines.is_empty() {
            break;
        }
        let i = r.below(lines.len());
        match r.below(7) {
            0 => {
                lines.remove(i);
            }
            1 => {
                let l = lines[i].clone();
                let j = r.below(lines.len());
                lines.insert(j, l);
            }
            2 => {
                let mut b = lines[i].clone().into_bytes();
                if !b.is_empty() {
                    let k = r.below(b.len());
                    b[k] = b"$%~?@!()[]{}.,:=<>#&+-*/ 0123456789aezAEZ\"_\n"[r.below(44)];
                }
                lines[i] = String::from_utf8_lossy(&b).into();
            }
            3 => {
                let l = lines[i].clone();
                let mut cut = r.below(l.len() + 1);
                while !l.is_char_boundary(cut) {
                    cut -= 1;
                }
                lines[i] = l[..cut].into();
            }
            4 => {
                lines[i] = format!(
                    "{} {}",
                    lines[i],
                    r.pick(&["...", "{", "}", "end on", "(", "\"", "mod 0", "/ 0"])
                )
            }
            5 => lines.insert(
                i,
                r.pick(&[
                    "on note",
                    "end on",
                    "end if",
                    "while (1 = 1)",
                    "end while",
                    "declare $q[2]",
                    "SET_CONDITION(X)",
                    "USE_CODE_IF(X)",
                    "END_USE_CODE",
                    "function f",
                    "end function",
                    "call f",
                ])
                .into(),
            ),
            _ => lines[i] = lines[i].replace('$', r.pick(&["%", "~", "@", "$$", ""])),
        }
    }
    lines.join("\n")
}

fn inputs(r: &mut Rng) -> Vec<Stamped<ScriptEvent>> {
    let mut v = Vec::new();
    let mut id = 1;
    let mut t = 0u64;
    for _ in 0..r.below(12) {
        t += r.below(4000) as u64;
        let key = 36 + r.below(60) as u8;
        match r.below(4) {
            0 | 1 => {
                v.push(Stamped {
                    time: t,
                    item: ScriptEvent::NoteOn {
                        id,
                        key,
                        velocity: (r.below(127) + 1) as f32 / 127.0,
                        pan: 0.0,
                        tune: 0.0,
                    },
                });
                v.push(Stamped {
                    time: t + r.below(10_000) as u64,
                    item: ScriptEvent::NoteOff {
                        id,
                        key,
                        velocity: 0.0,
                    },
                });
                id += 1;
            }
            2 => v.push(Stamped {
                time: t,
                item: ScriptEvent::Controller {
                    controller: r.below(130) as u8,
                    value: r.below(128) as f32 / 127.0,
                },
            }),
            _ => v.push(Stamped {
                time: t,
                item: ScriptEvent::Control {
                    control: 0,
                    value: r.below(101) as f32,
                },
            }),
        }
    }
    v.sort_by_key(|e| e.time);
    v
}

fn info() -> InstrumentInfo {
    InstrumentInfo {
        groups: vec![GroupInfo {
            id: 0,
            name: "main".into(),
            volume_db: 0.0,
            filter: Some((1000.0, 0.0)),
            attack: 0.0,
            release: 0.1,
            modulators: vec![("env".into(), 0)],
        }],
        zones: vec![ZoneInfo {
            id: 0,
            group: 0,
            keys: (0, 127),
            velocity: (1, 127),
            volume_db: 0.0,
            pan: 0.0,
        }],
        controls: vec![ControlInfo {
            id: 0,
            name: "Knob".into(),
            min: 0.0,
            max: 100.0,
            value: 0.0,
        }],
        persistent: vec![("Knob".into(), PersistentValue::Int(12))],
    }
}

fn play(
    src: &str,
    events: &[Stamped<ScriptEvent>],
    seed: u64,
) -> Option<(Vec<Stamped<ScriptAction>>, Vec<LogLine>)> {
    let engine = KspEngine::new(src).ok()?;
    let cfg = HostConfig {
        sample_rate: 48_000.0,
        seed,
        budget: Budget {
            interrupts: 20_000,
            memory_bytes: 1 << 20,
        },
    };
    let info = info();
    let mut h = ScriptHost::with_instrument(Box::new(engine), cfg, Some(&info));
    let mut out = Vec::new();
    let mut k = 0;
    let mut t = 0;
    while t < 60_000 {
        t += 512;
        while k < events.len() && events[k].time < t {
            h.input(Input::Event(events[k]), &mut out);
            k += 1;
        }
        h.input(Input::Horizon(t), &mut out);
        if t == 30_208 {
            h.input(Input::Reset(t), &mut out);
        }
    }
    let _ = h.take_persistent();
    Some((out, h.take_log()))
}

#[test]
fn the_engine_survives_generated_and_mutated_scripts() {
    let cases: u64 = std::env::var("PH_KSP_FUZZ_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(400);
    let first: u64 = std::env::var("PH_KSP_FUZZ_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let fx = fixtures();
    let mut compiled = 0;
    for seed in first..first + cases {
        let mut r = Rng(seed);
        let src = if r.chance(50) {
            let g = generated(&mut r);
            if std::env::var_os("PH_KSP_FUZZ_DEBUG").is_some()
                && let Err(e) = KspEngine::new(&g)
            {
                eprintln!("generated: {e}");
            }
            g
        } else {
            let base = fx[r.below(fx.len())].clone();
            mutate(&mut r, &base)
        };
        let ev = inputs(&mut r);
        let res = catch_unwind(AssertUnwindSafe(|| {
            let a = play(&src, &ev, seed);
            let b = play(&src, &ev, seed);
            assert_eq!(a, b, "the same script and input played differently");
            a.is_some()
        }));
        match res {
            Ok(true) => compiled += 1,
            Ok(false) => {}
            Err(_) => panic!(
                "fuzz case {seed} failed (PH_KSP_FUZZ_SEED={seed} PH_KSP_FUZZ_CASES=1); script:\n{src}"
            ),
        }
    }
    eprintln!("ksp fuzz: {cases} cases from seed {first}, {compiled} compiled and played");
    // the generator must mostly make scripts that compile, or it tests only the parser
    assert!(compiled * 5 >= cases, "only {compiled} of {cases} compiled");
}
