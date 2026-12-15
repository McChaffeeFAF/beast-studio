//! The Luau engine: sandbox, pinned globals and version, budget, memory cap, errors with
//! their line, `wait`, seeded randomness and the host API, through [`ScriptHost`].

use super::*;
use crate::engine::{Current, Notes, Pending};
use crate::host::{HostConfig, Input, ScriptHost};

fn cfg(budget: Budget) -> HostConfig {
    HostConfig {
        sample_rate: 48_000.0,
        seed: crate::script_seed(7),
        budget,
    }
}

fn host(src: &str) -> ScriptHost {
    host_with(src, Budget::default())
}

fn host_with(src: &str, budget: Budget) -> ScriptHost {
    ScriptHost::new(Box::new(LuauEngine::new(src).unwrap()), cfg(budget))
}

fn on(time: SampleTime, id: NoteId, key: u8) -> Input {
    Input::Event(Stamped {
        time,
        item: ScriptEvent::NoteOn {
            id,
            key,
            velocity: 0.8,
            pan: 0.0,
            tune: 0.0,
        },
    })
}

fn off(time: SampleTime, id: NoteId, key: u8) -> Input {
    Input::Event(Stamped {
        time,
        item: ScriptEvent::NoteOff {
            id,
            key,
            velocity: 0.0,
        },
    })
}

/// Feeds `inputs`, then a horizon far ahead; returns the actions and the log.
fn run(h: &mut ScriptHost, inputs: &[Input]) -> (Vec<Stamped<ScriptAction>>, Vec<LogLine>) {
    let mut out = Vec::new();
    for i in inputs {
        h.input(*i, &mut out);
    }
    h.input(Input::Horizon(1 << 40), &mut out);
    (out, h.take_log())
}

fn messages(log: &[LogLine]) -> String {
    log.iter()
        .map(|l| format!("[{} {:?}] {}", l.level.name(), l.line, l.message))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Runs `src` as a script's **init** under `limit` interrupt points; the result and the
/// points charged.
fn init_count(src: &str, limit: u64) -> (Result<(), ScriptError>, u64) {
    let mut e = LuauEngine::new(src).unwrap();
    e.set_budget(Budget::default());
    let mut rng = 1u64;
    let mut next = 0u32;
    let notes = Notes {
        sounding: Default::default(),
    };
    let mut pending = Pending::default();
    let mut log = Vec::new();
    let mut current: Option<Current> = None;
    let mut ctx = Ctx {
        now: 0,
        sample_rate: 48_000.0,
        used: 0,
        limit,
        rng: &mut rng,
        next_note: &mut next,
        current: current.as_mut(),
        notes: &notes,
        pending: &mut pending,
        log: &mut log,
    };
    let r = e.init(&mut ctx);
    (r, ctx.used)
}

fn count(src: &str) -> u64 {
    let (r, n) = init_count(src, u64::MAX);
    r.unwrap();
    n
}

// ------------------------------------------------------------------------ the sandbox

#[test]
fn the_global_names_are_pinned() {
    let mut h = host(
        r#"
        local g = getmetatable(_G) and getmetatable(_G).__index or _G
        local names = {}
        for k in pairs(g) do names[#names + 1] = tostring(k) end
        table.sort(names)
        log(table.concat(names, " "))
        "#,
    );
    let (_, log) = run(&mut h, &[]);
    assert_eq!(log.len(), 1, "{}", messages(&log));
    assert_eq!(
        log[0].message, GLOBALS,
        "a new global needs a sandbox review before this list changes"
    );
    for name in REMOVED_GLOBALS {
        assert!(!GLOBALS.split(' ').any(|g| g == *name), "{name}");
    }
    for name in HOST_GLOBALS {
        assert!(GLOBALS.split(' ').any(|g| g == *name), "{name}");
    }
}

/// The Luau version and compiler settings are part of the determinism contract: these are
/// T1a's exact counts (Luau 0.748, level 1). A Luau upgrade that changes them fails here,
/// and every budget and golden render must be reviewed.
#[test]
fn the_luau_version_and_its_interrupt_counts_are_pinned() {
    let lock = include_str!("../../../../Cargo.lock");
    let at = lock
        .find("name = \"luau0-src\"")
        .expect("luau0-src in Cargo.lock");
    let version = lock[at..].lines().nth(1).unwrap();
    assert_eq!(
        version,
        format!(
            "version = \"0.24.1+luau{}\"",
            LUAU_VERSION.trim_start_matches("0.")
        ),
        "the Luau release is part of the determinism contract"
    );
    let at = lock.find("name = \"mlua\"").expect("mlua in Cargo.lock");
    assert_eq!(
        lock[at..].lines().nth(1).unwrap(),
        format!("version = \"{MLUA_VERSION}\"")
    );
    assert_eq!(count(""), 1, "empty chunk");
    assert_eq!(count("for i = 1, 100 do end"), 101, "numeric for x100");
    assert_eq!(
        count("local i = 0 while i < 100 do i += 1 end"),
        101,
        "while x100"
    );
    assert_eq!(
        count("local function f() end for i = 1, 100 do f() end"),
        301,
        "call x100 at optimisation level 1 (101 at level 2)"
    );
    assert_eq!(count("for i = 1, 100 do now() end"), 201, "host call x100");
    assert_eq!(
        count("local x = 0 for i = 1, 100 do x = math.floor(i / 3) + math.abs(-i) end"),
        101,
        "fastcall builtins x100"
    );
    assert_eq!(
        count("local t = {1,2,3,4,5,6,7,8,9,10} for _, v in ipairs(t) do end"),
        13,
        "ipairs x10"
    );
}

/// Builtins that loop in C cost one interrupt point however much they do (T1a left
/// `table.concat` and comparator-less `table.sort` open): the memory cap, not the budget,
/// bounds them. Measured here so the docs can quote the numbers.
#[test]
fn c_loops_cost_one_point() {
    let setup = "local t = {} for i = 1, 1000 do t[i] = tostring(1000 - i) end\n";
    let base = count(setup);
    assert_eq!(
        base, 1002,
        "the setup: a loop (tostring is a FASTCALL builtin)"
    );
    assert_eq!(
        count(&format!("{setup}local s = table.concat(t)")) - base,
        1
    );
    assert_eq!(count(&format!("{setup}table.sort(t)")) - base, 1);
    let sorted = count(&format!(
        "{setup}table.sort(t, function(a, b) return a < b end)"
    )) - base;
    assert!(
        sorted > 10_000,
        "a comparator is a Luau call per comparison: {sorted}"
    );
    assert_eq!(count("local s = string.rep('x', 1000000)"), 2);
}

#[test]
fn files_the_os_the_network_and_modules_are_not_there() {
    // every try is a plain error, the script carries on, and nothing on disk is touched
    let dir = std::env::temp_dir().join(format!("ph-script-sandbox-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("secret.luau");
    std::fs::write(&file, "return 'secret'").unwrap();
    let path = file.to_string_lossy().replace('\\', "/");
    let module = path.trim_end_matches(".luau");
    let tries = [
        format!("io.open({path:?})"),
        format!("os.remove({path:?})"),
        "os.execute('echo hi')".to_string(),
        "os.getenv('PATH')".to_string(),
        "os.time()".to_string(),
        format!("require({module:?})"),
        "require('./secret')".to_string(),
        format!("dofile({path:?})"),
        format!("loadfile({path:?})"),
        "loadstring('return 1')()".to_string(),
        "load('return 1')()".to_string(),
        "socket.connect('example.com', 80)".to_string(),
        "http.get('http://example.com')".to_string(),
        "getfenv(1)".to_string(),
        "setfenv(1, {})".to_string(),
        "collectgarbage('count')".to_string(),
        "gcinfo()".to_string(),
        "print('hi')".to_string(),
        "math.randomseed(1)".to_string(),
        "string.dump(function() end)".to_string(),
        // the shared libraries are read-only
        "string.upper = nil".to_string(),
        "math.random = function() return 4 end".to_string(),
    ];
    let mut src = String::new();
    for (i, t) in tries.iter().enumerate() {
        src.push_str(&format!(
            "do local ok, err = pcall(function() {t} end) log({i}, ok, err ~= nil) end\n"
        ));
    }
    let mut h = host(&src);
    let (_, log) = run(&mut h, &[]);
    assert_eq!(log.len(), tries.len(), "{}", messages(&log));
    for (i, l) in log.iter().enumerate() {
        assert_eq!(
            l.message,
            format!("{i} false true"),
            "{} did not fail plainly",
            tries[i]
        );
    }
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "return 'secret'",
        "the file is untouched"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bytecode_is_refused_even_when_it_is_valid_text() {
    // Luau bytecode for `return 1` (version byte first); if it happens to be valid UTF-8 it
    // can be stored as a script, and loading it as text must refuse it
    let bytes = Compiler::new().compile("log('ran from bytecode')").unwrap();
    match std::str::from_utf8(&bytes) {
        Ok(text) => {
            let mut h = host(text);
            let (_, log) = run(&mut h, &[]);
            assert!(!h.running(), "{}", messages(&log));
            assert!(
                !log.iter().any(|l| l.message.contains("ran from bytecode")),
                "{}",
                messages(&log)
            );
        }
        Err(_) => {
            // not UTF-8: it cannot even be a script (scripts are `String`s); the loader is
            // still set to text only, so check that path with a lossy copy too
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let mut h = host(&text);
            let (_, log) = run(&mut h, &[]);
            assert!(!h.running(), "{}", messages(&log));
        }
    }
}

#[test]
fn instruments_cannot_reach_each_other() {
    // two instances: a global, a changed library or `_G` in one is not seen by the other
    let mut a = host(
        "shared = 42\nlocal ok = pcall(function() _G.marker = 'a' end)\nfunction on_note(e) log(shared, ok) end",
    );
    let mut b = host(
        "function on_note(e) log(shared, marker, rawget(_G, 'shared'), type(getmetatable(_G))) end",
    );
    let (_, la) = run(&mut a, &[on(0, 1, 60)]);
    let (_, lb) = run(&mut b, &[on(0, 1, 60)]);
    assert_eq!(la[0].message, "42 false", "the real globals are read-only");
    assert_eq!(lb[0].message, "nil nil nil nil");
}

// ------------------------------------------------------------------------ the host API

#[test]
fn a_harmony_script_plays_its_note_as_a_child_of_the_incoming_one() {
    let mut h =
        host("function on_note(e)\n  play_note(e.key + 7, e.velocity * 0.5, nil, e.id)\nend");
    let (out, log) = run(&mut h, &[on(10, 1, 60), off(500, 1, 60)]);
    assert!(log.is_empty(), "{}", messages(&log));
    let kinds: Vec<(u64, String)> = out
        .iter()
        .map(|a| match a.item {
            ScriptAction::NoteOn { key, velocity, .. } => (a.time, format!("on {key} {velocity}")),
            ScriptAction::NoteOff { key, .. } => (a.time, format!("off {key}")),
            other => (a.time, format!("{other:?}")),
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            (10, "on 60 0.8".into()),
            (10, "on 67 0.4".into()),
            (500, "off 60".into()),
            (500, "off 67".into()),
        ]
    );
}

#[test]
fn every_action_reaches_the_host() {
    let mut h = host(
        r#"
        function on_note(e)
          change_tune(e.id, -0.5)
          change_volume(e.id, -6)
          change_pan(e.id, 0.25, true)
          set_group_param(0, "gain", 0.5)
          set_zone_param(3, "cutoff", 1200)
          set_control(2, 0.75)
          local n = play_note(e.key + 12, 0.5, ms(10))
          change_tune(n, 1, true)
          set_timer(100, 7)
          log("note", e.id, e.key, now(), sample_rate(), event_id() == e.id)
        end
        function on_release(e) ignore_event() end
        function on_timer(token) log("timer", token, now()) end
        "#,
    );
    let (out, log) = run(&mut h, &[on(10, 1, 60), off(1000, 1, 60)]);
    assert_eq!(
        messages(&log),
        "[info Some(12)] note 1 60 10 48000 true\n[info Some(15)] timer 7 110"
    );
    let ScriptAction::NoteOn {
        tune, volume, pan, ..
    } = out[0].item
    else {
        panic!("{out:?}")
    };
    assert_eq!((tune, volume, pan), (-0.5, -6.0, 0.25));
    assert!(out.contains(&Stamped {
        time: 10,
        item: ScriptAction::GroupParam {
            group: 0,
            param: EngineParam::Gain,
            value: 0.5
        }
    }));
    assert!(out.contains(&Stamped {
        time: 10,
        item: ScriptAction::ZoneParam {
            zone: 3,
            param: EngineParam::Cutoff,
            value: 1200.0
        }
    }));
    assert!(out.contains(&Stamped {
        time: 10,
        item: ScriptAction::Control {
            control: 2,
            value: 0.75
        }
    }));
    // the octave note: 10 ms = 480 frames, retuned a semitone up
    let id = out
        .iter()
        .find_map(|a| match a.item {
            ScriptAction::NoteOn { id, key: 72, .. } => Some(id),
            _ => None,
        })
        .unwrap();
    assert!(out.contains(&Stamped {
        time: 10,
        item: ScriptAction::Tune {
            id,
            semitones: 1.0,
            relative: true
        }
    }));
    assert!(
        out.iter()
            .any(|a| a.time == 490
                && matches!(a.item, ScriptAction::NoteOff { id: x, .. } if x == id))
    );
    // the release was ignored: the incoming note keeps sounding
    assert!(
        !out.iter()
            .any(|a| matches!(a.item, ScriptAction::NoteOff { id: 1, .. }))
    );
}

#[test]
fn wait_suspends_a_callback_in_sample_time() {
    let mut h = host(
        r#"
        function on_note(e)
          log("start", now())
          for i = 1, 3 do
            wait(100)
            change_tune(e.id, i * 0.1)
          end
          log("done", now())
        end
        "#,
    );
    let (out, log) = run(&mut h, &[on(10, 1, 60)]);
    assert_eq!(
        messages(&log),
        "[info Some(3)] start 10\n[info Some(8)] done 310"
    );
    let tunes: Vec<u64> = out
        .iter()
        .filter(|a| matches!(a.item, ScriptAction::Tune { .. }))
        .map(|a| a.time)
        .collect();
    assert_eq!(tunes, vec![110, 210, 310]);
    // a reset abandons a suspended callback
    let mut h = host("function on_note(e) wait(100) log('resumed') end");
    let mut o = Vec::new();
    h.input(on(10, 1, 60), &mut o);
    h.input(Input::Horizon(50), &mut o);
    h.input(Input::Reset(0), &mut o);
    h.input(Input::Horizon(1000), &mut o);
    assert!(h.take_log().is_empty());
    // wait inside a coroutine the script made is refused plainly
    let mut h = host(
        "function on_note(e) local co = coroutine.create(function() wait(10) end) log(coroutine.resume(co)) end",
    );
    let (_, log) = run(&mut h, &[on(0, 1, 60)]);
    assert!(
        log[0].message.starts_with("false") && log[0].message.contains("wait()"),
        "{}",
        messages(&log)
    );
}

#[test]
fn randomness_is_the_hosts_seeded_stream() {
    let src = "function on_note(e) log(math.random(), math.random(10), math.random(-3, 3)) end";
    let a = run(&mut host(src), &[on(0, 1, 60), on(5, 2, 61)]).1;
    let b = run(&mut host(src), &[on(0, 1, 60), on(5, 2, 61)]).1;
    assert_eq!(a, b, "same seed, same numbers");
    let mut c = ScriptHost::new(
        Box::new(LuauEngine::new(src).unwrap()),
        HostConfig {
            seed: crate::script_seed(8),
            ..cfg(Budget::default())
        },
    );
    let c = run(&mut c, &[on(0, 1, 60), on(5, 2, 61)]).1;
    assert_ne!(a, c, "another seed, other numbers");
    // a reset restarts the stream
    let mut h = host(src);
    let first = run(&mut h, &[on(0, 1, 60)]).1;
    let mut o = Vec::new();
    h.input(Input::Reset(0), &mut o);
    let again = run(&mut h, &[on(0, 1, 60)]).1;
    assert_eq!(first, again);
}

#[test]
fn logs_never_show_addresses() {
    let mut h = host(
        r#"
        function on_note(e)
          log({}, print, e, tostring({}), 0.1, 1/3, 2^53, -0.0, 1e300)
          error({})
        end
        "#,
    );
    let (_, log) = run(&mut h, &[on(0, 1, 60)]);
    let text = messages(&log);
    assert!(!text.contains("0x"), "{text}");
    assert_eq!(
        log[0].message,
        "table nil table table: <address> 0.1 0.3333333333333333 9007199254740992 -0 1e+300"
    );
    assert_eq!(log[1].level, LogLevel::Error);
}

/// `pairs` over string and number keys runs in the same order every time (Luau hashes
/// strings without a random seed): `docs/formats/luau-api.md` says scripts must sort when
/// they need an order over other keys.
#[test]
fn pairs_order_over_strings_and_numbers_is_stable() {
    let src = r#"
        local t = {}
        for i = 1, 50 do t["k" .. i] = i; t[i * 7.5] = i end
        local s = {}
        for k in pairs(t) do s[#s + 1] = tostring(k) end
        log(table.concat(s, ","))
    "#;
    let a = run(&mut host(src), &[]).1;
    let b = run(&mut host(src), &[]).1;
    assert_eq!(a, b);
}

// ------------------------------------------------------------------------ errors

#[test]
fn a_syntax_error_names_its_line_and_stops_the_script() {
    let mut h = host("function on_note(e)\n  play_note(e.key\nend\n");
    assert!(!h.running());
    let (out, log) = run(&mut h, &[on(0, 1, 60)]);
    assert_eq!(out.len(), 1, "the note plays unscripted: {out:?}");
    let err = &log[0];
    assert_eq!(err.level, LogLevel::Error);
    assert_eq!(err.line, Some(3), "{}", messages(&log));
    assert!(
        err.message.starts_with("init callback: "),
        "{}",
        err.message
    );
    assert!(!err.message.contains("script:"), "{}", err.message);
    assert!(
        log[1].message.contains("does not compile"),
        "{}",
        messages(&log)
    );
}

#[test]
fn a_runtime_error_names_its_line_and_the_note_plays_unscripted() {
    let mut h = host(
        "local n = 0\nfunction on_note(e)\n  n += 1\n  if n == 1 then\n    local x = nil\n    x.boom = 1\n  end\n  play_note(e.key + 7, 0.5, nil, e.id)\n  play_note(200, 0.5)\nend\n",
    );
    let (out, log) = run(&mut h, &[on(0, 1, 60), on(10, 2, 62)]);
    assert!(h.running(), "a callback error does not stop the script");
    assert_eq!(log.len(), 2, "{}", messages(&log));
    assert_eq!(log[0].line, Some(6), "{}", messages(&log));
    assert!(
        log[0].message.contains("attempt to index nil"),
        "{}",
        log[0].message
    );
    // a bad argument to a host function is reported at the calling line
    assert_eq!(log[1].line, Some(9), "{}", messages(&log));
    assert!(log[1].message.contains("key 200"), "{}", log[1].message);
    // both notes played, unscripted (their callbacks failed: nothing they did is kept)
    let ons: Vec<u8> = out
        .iter()
        .filter_map(|a| match a.item {
            ScriptAction::NoteOn { key, .. } => Some(key),
            _ => None,
        })
        .collect();
    assert_eq!(ons, vec![60, 62]);
}

// ------------------------------------------------------------------------ budget, memory

#[test]
fn an_endless_loop_stops_at_the_budget_and_pcall_cannot_swallow_it() {
    let budget = Budget {
        interrupts: 10_000,
        ..Budget::default()
    };
    let src = r#"
        function on_note(e)
          play_note(e.key + 7, 0.5)
          while true do
            pcall(function() while true do end end)
          end
        end
        function on_release(e) log("still running") end
    "#;
    let mut h = host_with(src, budget);
    let (out, log) = run(&mut h, &[on(0, 1, 60), off(100, 1, 60)]);
    assert_eq!(h.overruns(), 1);
    assert!(h.running(), "an overrun stops the callback, not the script");
    assert!(
        log[0].message.contains("budget of 10000"),
        "{}",
        messages(&log)
    );
    assert_eq!(log[1].message, "still running");
    // the harmony it played before the loop is dropped; the note itself plays
    let ons: Vec<u8> = out
        .iter()
        .filter_map(|a| match a.item {
            ScriptAction::NoteOn { key, .. } => Some(key),
            _ => None,
        })
        .collect();
    assert_eq!(ons, vec![60]);
    // the stop is at the same point every time
    let (r, used) = init_count("while true do end", 10_000);
    assert!(r.unwrap_err().overrun);
    assert_eq!(used, 10_001);
}

#[test]
fn a_script_that_raises_the_budget_text_itself_is_not_an_overrun() {
    let mut h = host("function on_note(e) error('the callback ran past its budget') end");
    let (_, log) = run(&mut h, &[on(0, 1, 60)]);
    assert_eq!(h.overruns(), 0);
    assert_eq!(log[0].line, Some(1), "{}", messages(&log));
}

#[test]
fn runaway_memory_stops_the_script_for_good() {
    let budget = Budget {
        memory_bytes: 2 << 20,
        ..Budget::default()
    };
    for grow in [
        "local t = {} for i = 1, 1e9 do t[i] = i end",
        "local s = string.rep('x', 64 * 1024 * 1024)",
        "local s = 'x' while true do s = s .. s end",
    ] {
        let src = format!(
            "function on_note(e)\n  play_note(e.key + 7, 0.5)\n  {grow}\nend\nfunction on_release(e) log('ran') end"
        );
        let mut h = host_with(&src, budget);
        let (out, log) = run(&mut h, &[on(0, 1, 60), off(10, 1, 60)]);
        assert!(!h.running(), "{grow}: {}", messages(&log));
        assert!(
            log.iter().any(|l| l.message.contains("memory cap")),
            "{grow}: {}",
            messages(&log)
        );
        assert!(!log.iter().any(|l| l.message == "ran"), "stopped for good");
        // the note and its release play unscripted; the harmony is dropped
        assert_eq!(out.len(), 2, "{grow}: {out:?}");
    }
    // a script that swallows the error with pcall is still held at the cap
    let src = "function on_note(e)\n  local ok = pcall(function() local s = string.rep('x', 64 * 1024 * 1024) end)\n  log(ok)\nend";
    let mut h = host_with(src, budget);
    let (_, log) = run(&mut h, &[on(0, 1, 60)]);
    assert_eq!(log[0].message, "false");
    assert!(h.running());
}

#[test]
fn the_compiler_setting_changes_the_count_so_it_is_pinned() {
    assert_eq!(OPT_LEVEL, 1);
    assert_eq!(DEBUG_LEVEL, 1);
    // the same loop at level 2 inlines the call: the pinned level must stay 1
    let lua = Lua::new();
    lua.set_compiler(Compiler::new().set_optimization_level(2));
    let n = Rc::new(Cell::new(0u64));
    let c = n.clone();
    lua.set_interrupt(move |_| {
        c.set(c.get() + 1);
        Ok(VmState::Continue)
    });
    lua.load("local function f() end for i = 1, 100 do f() end")
        .exec()
        .unwrap();
    assert_eq!(n.get(), 101);
}

#[test]
fn address_sanitizer() {
    assert_eq!(sanitize("table: 0x000001f2a"), "table: <address>");
    assert_eq!(sanitize("value 0x10"), "value 0x10");
    assert_eq!(
        sanitize("a function: 0xdeadbeef and thread: 0x1234abcd."),
        "a function: <address> and thread: <address>."
    );
    assert_eq!(line_in("script:12: oops"), Some(12));
    assert_eq!(
        line_in("[string \"x\"]:3: a\nscript:4: in function"),
        Some(4)
    );
    assert_eq!(line_in("myscript:9: x"), None);
}

/// Every example in `docs/formats/luau-api.md` and the four shipped example scripts load,
/// run their callbacks on a few notes, controllers, controls and timers, and log no error.
#[test]
fn the_documented_examples_run_without_an_error() {
    let doc = include_str!("../../../../docs/formats/luau-api.md");
    let mut blocks: Vec<String> = doc
        .split("```lua\n")
        .skip(1)
        .map(|b| b.split("```").next().unwrap().to_string())
        .collect();
    blocks.push(
        include_str!("../../../../crates/ph-sampler-formats/src/build/examples/legato.luau").into(),
    );
    blocks.push(
        include_str!("../../../../crates/ph-sampler-formats/src/build/examples/humanize.luau")
            .into(),
    );
    blocks.push(
        include_str!("../../../../crates/ph-sampler-formats/src/build/examples/strum.luau").into(),
    );
    blocks.push(
        include_str!(
            "../../../../crates/ph-sampler-formats/src/build/examples/legato_harmony.luau"
        )
        .into(),
    );
    assert!(blocks.len() >= 10, "{}", blocks.len());
    for src in &blocks {
        let mut h = host(src);
        assert!(h.running(), "{src}");
        let ev = |time, item| Input::Event(Stamped { time, item });
        let inputs = [
            ev(
                0,
                ScriptEvent::Controller {
                    controller: 1,
                    value: 0.5,
                },
            ),
            on(10, 1, 60),
            on(2000, 2, 64), // over the held 60: a legato transition
            off(2500, 1, 60),
            ev(
                3000,
                ScriptEvent::Control {
                    control: 0,
                    value: 0.75,
                },
            ),
            on(3010, 3, 67),
            off(3015, 3, 67), // released at once: before a humanized start
            off(9000, 2, 64),
        ];
        let (out, log) = run(&mut h, &inputs);
        assert!(h.running(), "{src}\n{}", messages(&log));
        assert!(
            log.iter().all(|l| l.level != LogLevel::Error),
            "{src}\n{}",
            messages(&log)
        );
        assert!(!out.is_empty(), "{src}");
    }
}

/// What real scripts spend (M3b/T3, the numbers in `docs/formats/script-host.md` §4): the
/// three shipped examples and the perf bench's piano script, over a 64-note chord with
/// controllers, releases and a legato run. The smallest budget each needs per callback and the
/// smallest memory cap it runs under, found by bisection.
#[test]
fn real_scripts_use_a_sliver_of_the_budget_and_the_memory_cap() {
    let piano = r#"
local wheel, expression, bend = 0.5, 1, 0
local count = 0
function on_controller(c, v)
  if c == 1 then wheel = v elseif c == 11 then expression = v elseif c == 128 then bend = v end
end
function on_note(e)
  count += 1
  local v = e.velocity ^ (0.6 + 0.8 * wheel)
  v = math.clamp(v + 0.06 * (math.random() - 0.5), 0.05, 1)
  change_volume(e.id, 20 * math.log10(v / math.max(e.velocity, 0.01)) - 6 * (1 - expression))
  change_tune(e.id, 0.05 * (math.random() - 0.5) + 0.5 * bend)
  if count % 8 == 0 then
    for i = 1, 4 do wait(ms(10)) change_volume(e.id, 0.5, true) end
  end
end
function on_release(e) if count % 100 == 0 then log("notes", count) end end
"#;
    let scripts = [
        (
            "legato",
            include_str!("../../../../crates/ph-sampler-formats/src/build/examples/legato.luau"),
        ),
        (
            "humanize",
            include_str!("../../../../crates/ph-sampler-formats/src/build/examples/humanize.luau"),
        ),
        (
            "strum",
            include_str!("../../../../crates/ph-sampler-formats/src/build/examples/strum.luau"),
        ),
        (
            "legato harmony",
            include_str!(
                "../../../../crates/ph-sampler-formats/src/build/examples/legato_harmony.luau"
            ),
        ),
        ("bench piano", piano),
    ];
    let mut inputs = Vec::new();
    let ev = |time, item| Input::Event(Stamped { time, item });
    for c in [1u8, 11, 128] {
        inputs.push(ev(
            0,
            ScriptEvent::Controller {
                controller: c,
                value: 0.4,
            },
        ));
    }
    for n in 0..64u32 {
        inputs.push(on(10 + n as u64 * 15, n + 1, 30 + n as u8));
    }
    for n in 0..64u32 {
        inputs.push(off(48_000 + n as u64, n + 1, 30 + n as u8));
    }
    let runs_within = |src: &str, budget: Budget| {
        let mut h = host_with(src, budget);
        let (_, _) = run(&mut h, &inputs);
        h.running() && h.overruns() == 0
    };
    let smallest = |ok: &dyn Fn(u64) -> bool, mut hi: u64| {
        let mut lo = 1;
        assert!(ok(hi));
        while lo < hi {
            let mid = (lo + hi) / 2;
            if ok(mid) { hi = mid } else { lo = mid + 1 }
        }
        lo
    };
    for (name, src) in scripts {
        let points = smallest(
            &|n| {
                runs_within(
                    src,
                    Budget {
                        interrupts: n,
                        ..Budget::default()
                    },
                )
            },
            1_000_000,
        );
        let memory = smallest(
            &|m| {
                runs_within(
                    src,
                    Budget {
                        memory_bytes: m as usize,
                        ..Budget::default()
                    },
                )
            },
            16 << 20,
        );
        eprintln!(
            "{name}: at most {points} interrupt points a callback, runs under a {memory}-byte cap"
        );
        assert!(
            points < 10_000,
            "{name}: {points} points: under 1% of the budget"
        );
        assert!(
            memory < 2 << 20,
            "{name}: {memory} bytes: under 1/8 of the cap"
        );
    }
    // what the whole budget costs in time (printed for the docs, not asserted: it is the
    // machine's): a runaway loop stopped at 1 000 000 points
    let mut h = host("function on_note(e) local x = 0 while true do x += 1 end end");
    let t = std::time::Instant::now();
    let _ = run(&mut h, &[on(0, 1, 60)]);
    eprintln!("a runaway callback stops after {:?}", t.elapsed());
    assert_eq!(h.overruns(), 1);
}
