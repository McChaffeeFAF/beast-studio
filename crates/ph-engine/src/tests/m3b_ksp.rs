//! M3b/T5: the KSP fixtures (`ph-script/tests/fixtures/ksp/`) through the engine, each
//! against a generated native instrument (a `gen:tone` zone per group, nothing from
//! `assets/`): its header's notes and controllers are a pattern, at 125 bpm so one tick is
//! half a millisecond.
//!
//! - every fixture plays, its script keeps running, and the header's `log "…"` lines are in
//!   the engine's script log;
//! - **oracles:** where a script's effect is a model edit (transpose, fixed velocity, an
//!   added note, velocity layers, a disallowed group, a group tune), the scripted render
//!   equals the unscripted render of the edited model;
//! - the fixtures with `wait`, `random` and an overrun render bit-identically live and
//!   offline across block and buffer sizes.
//!
//! The host-tier traces (every action, every log line) are `ph-script/tests/ksp_fixtures.rs`.

use super::m3b_scripts::{check_live_matches_offline, run_sim_counted};
use super::*;

fn fixture(n: u32) -> String {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ph-script/tests/fixtures/ksp");
    let name = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .find(|f| f.starts_with(&format!("{n:02}_")))
        .unwrap();
    std::fs::read_to_string(dir.join(name)).unwrap()
}

const FIXTURES: u32 = 31;

/// What a fixture's header plays.
#[derive(Clone, Debug, Default)]
struct Played {
    /// (key, velocity 1..127, start ms, end ms)
    notes: Vec<(u8, u8, u64, u64)>,
    /// (controller, value 0..127, ms)
    ccs: Vec<(u8, u8, u64)>,
    /// The header moves widgets (`ui $x=v`), which a pattern cannot.
    ui: bool,
}

fn header_input(src: &str) -> Played {
    let header = &src[..src.find('}').unwrap()];
    let mut p = Played::default();
    let Some(at) = header.find("input:") else {
        return p;
    };
    let end = header[at..].find("expect").map_or(header.len(), |e| at + e);
    let text = header[at + 6..end].replace(['\n', '(', ';'], ",");
    let mut open: Vec<(u8, u8, u64)> = Vec::new();
    for item in text.split(',') {
        let w: Vec<&str> = item.split_whitespace().collect();
        let Some(first) = w
            .iter()
            .position(|x| matches!(*x, "on" | "off" | "cc" | "ui"))
        else {
            continue;
        };
        let w = &w[first..];
        let Some(ms) = w
            .iter()
            .find(|x| x.starts_with('@'))
            .and_then(|x| x.trim_start_matches('@').parse::<u64>().ok())
        else {
            continue;
        };
        match w[0] {
            "on" => {
                let (k, v) = w[1].split_once('/').unwrap();
                open.push((k.parse().unwrap(), v.parse().unwrap(), ms));
            }
            "off" => {
                let key: u8 = w[1].parse().unwrap();
                let i = open.iter().position(|o| o.0 == key).unwrap();
                let (k, v, start) = open.remove(i);
                p.notes.push((k, v, start, ms));
            }
            "cc" => {
                let (c, v) = w[1].split_once('=').unwrap();
                p.ccs.push((c.parse().unwrap(), v.parse().unwrap(), ms));
            }
            _ => p.ui = true,
        }
    }
    // a key the header never lets go is held to the end
    for (k, v, start) in open {
        p.notes.push((k, v, start, 900));
    }
    p
}

/// The `log "…"` lines a header expects.
fn header_logs(src: &str) -> Vec<String> {
    let header = &src[..src.find('}').unwrap()];
    let mut out = Vec::new();
    let mut rest = header;
    while let Some(i) = rest.find("log \"") {
        rest = &rest[i + 5..];
        let j = rest.find('"').unwrap();
        out.push(rest[..j].to_string());
        rest = &rest[j + 1..];
    }
    out
}

/// One group per name; `zone` shapes each group's zone.
#[derive(Clone)]
struct Inst {
    groups: Vec<&'static str>,
    zone: fn(usize, &mut Zone),
    group: fn(usize, &mut Group),
    controls: Vec<Control>,
    persistent: Vec<(&'static str, i64)>,
}

/// A control as the fixture's instrument has it (menus get one label per entry).
fn control(name: &str, kind: ControlKind, lo: f32, hi: f32) -> Control {
    let mut c = Control::new(name, kind, lo, hi);
    if kind == ControlKind::Menu {
        c.display.labels = (0..=hi as usize).map(|i| format!("entry {i}")).collect();
    }
    c
}

fn inst_for(n: u32) -> Inst {
    let mut i = Inst {
        groups: vec!["main"],
        zone: |_, _| {},
        group: |_, _| {},
        controls: Vec::new(),
        persistent: Vec::new(),
    };
    match n {
        9 => {
            i.zone = |_, z| {
                z.volume_db = -3.0;
                z.pan = -0.2;
            }
        }
        12 => i.groups = vec!["soft", "medium", "loud"],
        16 | 17 => i.groups = vec!["body", "noise"],
        19 => {
            for (name, kind, lo, hi) in [
                ("Spread", ControlKind::Knob, 0.0, 100.0),
                ("Depth", ControlKind::Slider, -50.0, 50.0),
                ("Mode", ControlKind::Menu, 0.0, 2.0),
                ("Hold", ControlKind::Switch, 0.0, 1.0),
                ("Trigger", ControlKind::Button, 0.0, 1.0),
                ("Info", ControlKind::Label, 0.0, 0.0),
            ] {
                i.controls.push(control(name, kind, lo, hi));
            }
        }
        20 => i
            .controls
            .push(control("Cut", ControlKind::Slider, 0.0, 1000.0)),
        28 => i.groups = vec!["a", "b"],
        29 => {
            i.controls = vec![
                control("Pick", ControlKind::Menu, 0.0, 1.0),
                control("Gain", ControlKind::Knob, 0.0, 10.0),
                control("Go", ControlKind::Button, 0.0, 1.0),
            ];
            i.persistent = vec![("Keep", 5)];
        }
        21 => {
            i.group = |_, g| {
                g.filter = Some(Filter {
                    kind: FilterKind::LowPass24,
                    cutoff: 1000.0,
                    resonance: 0.0,
                    key_track: 0.0,
                    env_depth: 0.0,
                });
                g.extra.insert("ksp.amp_env".into(), "amp shape".into());
            }
        }
        _ => {}
    }
    i
}

/// A song: the instrument, `script`, and `played` as one pattern clip.
fn song(inst: &Inst, script: Option<&str>, played: &Played) -> Project {
    let mut e = Edit::new(&Project::empty("ksp"));
    e.update_settings(|s| s.bpm = 125.0).unwrap();
    let i = e.add_instrument(HausInstrument::new("Ksp")).unwrap();
    // distinct pitches per group, so a wrong group is heard
    for (k, name) in inst.groups.iter().enumerate() {
        let mut g = Group::new(name);
        g.amp_env.release = 0.05;
        (inst.group)(k, &mut g);
        let g = e.add_group(i, g).unwrap();
        let mut z = Zone::new(
            g,
            SampleRef::File("gen:tone".into()),
            KeyRange::ALL,
            69 - 5 * k as u8,
        );
        (inst.zone)(k, &mut z);
        e.add_zone(i, z).unwrap();
    }
    for c in &inst.controls {
        e.add_control(i, c.clone()).unwrap();
    }
    if let Some(s) = script {
        let mut script = InstrumentScript::new(ScriptLanguage::Ksp, s);
        for (k, v) in &inst.persistent {
            script.persistent.insert(k.to_string(), (*v).into());
        }
        e.set_script(i, Some(script)).unwrap();
    }
    let ch = e
        .add_channel(
            "Ksp",
            InstrumentSpec::MultiSampler {
                library: None,
                instrument: Some(i),
                params: Default::default(),
            },
        )
        .unwrap();
    let pat = e.add_pattern("Input").unwrap();
    for &(key, vel, start, end) in &played.notes {
        let mut n = NoteSpec::new(key, start * 2, (end - start) * 2);
        n.velocity = vel as f32 / 127.0;
        e.add_note(pat, ch, n).unwrap();
    }
    for &(c, v, ms) in &played.ccs {
        e.add_cc_point(
            pat,
            ch,
            CcPointSpec {
                controller: Controller::Cc(c),
                tick: ms * 2,
                value: v as f64 / 127.0,
                curve: CurveKind::Hold,
                tension: 0.0,
            },
        )
        .unwrap();
    }
    e.add_clip(0, pat, 0).unwrap();
    e.finish().0
}

const FRAMES: usize = 48_000;

fn play() -> Vec<(usize, Act)> {
    vec![(0, Act::T(TransportCommand::Play))]
}

fn offline(p: &Project) -> [Vec<f32>; 2] {
    run_offline(p, &play(), FRAMES, 256, 1)
}

fn max_diff(a: &[Vec<f32>; 2], b: &[Vec<f32>; 2]) -> f32 {
    (0..2)
        .flat_map(|c| a[c].iter().zip(&b[c]).map(|(x, y)| (x - y).abs()))
        .fold(0.0, f32::max)
}

#[test]
fn every_ksp_fixture_plays_through_the_engine() {
    for n in 1..=FIXTURES {
        let src = fixture(n);
        let played = header_input(&src);
        let p = song(&inst_for(n), Some(&src), &played);
        let (out, underruns, inst) = run_sim_counted(&p, &play(), FRAMES, 256, 256, 1);
        assert_eq!(underruns, 0, "fixture {n}");
        assert_eq!(inst.len(), 1, "fixture {n}: {inst:?}");
        let lines = &inst[0].lines;
        assert!(inst[0].running, "fixture {n}: {lines:#?}");
        let errors: Vec<_> = lines.iter().filter(|l| l.level == "error").collect();
        // (on init runs again at the transport's start: its lines can appear twice)
        let expected = match n {
            2 => Some("division by zero"),
            25 => Some("ran past its budget"),
            _ => None,
        };
        match expected {
            Some(e) => assert!(
                !errors.is_empty() && errors.iter().all(|l| l.message.contains(e)),
                "fixture {n}: {lines:#?}"
            ),
            None => assert!(errors.is_empty(), "fixture {n}: {lines:#?}"),
        }
        // the header's log lines, except those a widget move triggers
        let from_ui = [
            "spread 30",
            "mode 20",
            "hold 1",
            "trigger",
            "moved 0",
            "ui 32769 32769",
            "picked 1 cb ok",
        ];
        for want in header_logs(&src) {
            if played.ui && from_ui.contains(&want.as_str()) {
                continue;
            }
            assert!(
                lines.iter().any(|l| l.level == "info" && l.message == want),
                "fixture {n}: no log line {want:?}: {lines:#?}"
            );
        }
        // the offline render agrees, and anything with notes sounds
        let off = offline(&p);
        assert!(
            max_diff(&out, &off) == 0.0,
            "fixture {n}: live and offline differ"
        );
        if !played.notes.is_empty() {
            assert!(
                peak(&off[0]).max(peak(&off[1])) > 0.001,
                "fixture {n} is silent"
            );
        }
    }
}

/// The scripted render of fixture `n` equals the unscripted render of `model` playing
/// `played` (to `tol`: 0 is bit-identical).
fn oracle(n: u32, inst: &Inst, played: &Played, tol: f32) {
    let src = fixture(n);
    let scripted = offline(&song(&inst_for(n), Some(&src), &header_input(&src)));
    let plain = offline(&song(inst, None, played));
    assert!(peak(&plain[0]) > 0.01, "fixture {n}: the oracle is silent");
    let d = max_diff(&scripted, &plain);
    assert!(d <= tol, "fixture {n}: differs from its oracle by {d}");
}

#[test]
fn ksp_fixtures_match_their_model_oracles() {
    // 04: every note a whole tone up
    let p = header_input(&fixture(4));
    let mut up = p.clone();
    up.notes.iter_mut().for_each(|n| n.0 += 2);
    oracle(4, &inst_for(4), &up, 0.0);
    // 05: every velocity 64
    let mut fixed = header_input(&fixture(5));
    fixed.notes.iter_mut().for_each(|n| n.1 = 64);
    oracle(5, &inst_for(5), &fixed, 0.0);
    // 06: a fifth up at velocity - 10, for as long as the key
    let mut fifth = header_input(&fixture(6));
    let n = fifth.notes[0];
    fifth.notes.push((n.0 + 7, n.1 - 10, n.2, n.3));
    oracle(6, &inst_for(6), &fifth, 0.0);
    // 10: every note doubled an octave up for as long as its key
    let mut double = header_input(&fixture(10));
    for n in double.notes.clone() {
        double.notes.push((n.0 + 12, n.1, n.2, n.3));
    }
    oracle(10, &inst_for(10), &double, 0.0);
    // 11: three hits of 40 ms, 60 ms apart, fading
    let r = Played {
        notes: vec![(72, 100, 0, 40), (72, 80, 60, 100), (72, 60, 120, 160)],
        ..Played::default()
    };
    oracle(11, &inst_for(11), &r, 0.0);
    // 12: velocity layers = groups with velocity ranges
    let mut layers = inst_for(12);
    layers.zone = |k, z| {
        z.velocity = [
            VelRange { lo: 1, hi: 40 },
            VelRange { lo: 41, hi: 100 },
            VelRange { lo: 101, hi: 127 },
        ][k]
    };
    oracle(12, &layers, &header_input(&fixture(12)), 0.0);
    // 13 and 22: nothing changes the notes
    for n in [13, 22] {
        oracle(n, &inst_for(n), &header_input(&fixture(n)), 0.0);
    }
    // 16 and 17: the group "noise" never plays = an instrument without it
    for n in [16, 17] {
        let body = Inst {
            groups: vec!["body"],
            ..inst_for(n)
        };
        oracle(n, &body, &header_input(&fixture(n)), 0.0);
    }
    // 23: group tune +7.2 semitones (set_engine_par) = the zone tuned 7 semitones 20 cents
    let mut tuned = inst_for(23);
    tuned.zone = |_, z| {
        z.tune = 7;
        z.fine = 20.0;
    };
    oracle(23, &tuned, &header_input(&fixture(23)), 1e-3);

    // 08 and 09 send per-event tune, volume and pan as absolute values (the zone's own
    // offsets taken out in mode 0): before their first wait (100 ms) they sound like a zone
    // edited to the same values
    let first = |n: u32, inst: &Inst| {
        let src = fixture(n);
        let played = header_input(&src);
        let scripted = offline(&song(&inst_for(n), Some(&src), &played));
        let plain = offline(&song(inst, None, &played));
        let cut = FRAMES / 10 - 512; // before the 100 ms change (and its smoothing)
        let d = (0..2)
            .flat_map(|c| (0..cut).map(move |i| (c, i)))
            .map(|(c, i)| (scripted[c][i] - plain[c][i]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            peak(&plain[0][..cut]) > 0.01,
            "fixture {n}: the oracle is silent"
        );
        assert!(
            d <= 1e-4,
            "fixture {n}: the first 100 ms differ from the oracle by {d}"
        );
    };
    let mut cents = inst_for(8);
    cents.zone = |_, z| z.fine = 50.0;
    first(8, &cents);
    let mut moved = inst_for(9);
    moved.zone = |_, z| {
        z.volume_db = -6.0;
        z.pan = 0.3;
    };
    first(9, &moved);

    // 21: group volume -30 dB through set_engine_par (the pan moves it right, the filter
    // opens fully): the sum of both sides is about 30 dB under the unscripted render
    let src = fixture(21);
    let played = header_input(&src);
    let scripted = offline(&song(&inst_for(21), Some(&src), &played));
    let plain = offline(&song(&inst_for(21), None, &played));
    let level = |x: &[Vec<f32>; 2]| peak(&x[0]) + peak(&x[1]);
    let db = 20.0 * (level(&scripted) / level(&plain)).log10();
    assert!((-34.0..=-26.0).contains(&db), "fixture 21: {db} dB");
}

/// `wait`, `random` and an overrun: bit-identical live and offline, across block and buffer
/// sizes, and a stop and restart.
#[test]
fn ksp_waits_random_and_overruns_render_live_exactly_as_offline() {
    for n in [7, 8, 9, 11, 24, 25, 26] {
        let src = fixture(n);
        let p = song(&inst_for(n), Some(&src), &header_input(&src));
        let script = vec![
            (0, Act::T(TransportCommand::Play)),
            (24_064, Act::T(TransportCommand::Stop)),
            (24_064 + 2048, Act::T(TransportCommand::Play)),
        ];
        let out = check_live_matches_offline(&p, &script, FRAMES);
        if n != 7 {
            assert!(peak(&out[0]) > 0.01, "fixture {n}");
        }
    }
}

/// M3b/T7: a control moved right after a script edit, before the audio thread started the
/// plan with the edited script, still runs `on ui_control`. That plan never ran, so the plan
/// with the move makes the instance afresh; it starts from the values the unrun plan had
/// (its `init` sees them) and hears the move at its first block, exactly as when the plan
/// ran first. No timing wait: the two snapshots reach the engine with no audio pulled
/// between them, which is the race, made certain.
#[test]
fn a_control_moved_before_the_new_script_runs_still_reaches_on_ui_control() {
    const KNOB: &str = "on init
    declare ui_knob $Level (0, 100, 1)
    message(\"init \" & $Level)
end on
on ui_control ($Level)
    message(\"level \" & $Level)
end on
";
    let mut inst = inst_for(0);
    inst.controls
        .push(control("Level", ControlKind::Knob, 0.0, 100.0));
    let before = song(&inst, Some(KNOB), &Played::default());
    // the script edit (a new identity: a new instance), then the move on top of it
    let edited = {
        let mut e = Edit::new(&before);
        let s = InstrumentScript::new(ScriptLanguage::Ksp, &format!("{{ edited }}\n{KNOB}"));
        e.set_script(InstrumentId(0), Some(s)).unwrap();
        e.finish().0
    };
    let moved = {
        let mut e = Edit::new(&edited);
        e.set_control_value(InstrumentId(0), ControlId(0), 30.0)
            .unwrap();
        e.finish().0
    };
    let (edited, moved) = (Arc::new(edited), Arc::new(moved));
    let messages = |gap: usize| {
        let acts = vec![
            (0, Act::T(TransportCommand::Play)),
            (4096, Act::P(edited.clone())),
            (4096 + gap, Act::P(moved.clone())),
        ];
        let (_, underruns, inst) = run_sim_counted(&before, &acts, 16_384, 256, 256, 1);
        assert_eq!(underruns, 0);
        assert_eq!(inst.len(), 1, "{inst:?}");
        inst[0]
            .lines
            .iter()
            .filter(|l| l.level == "info")
            .map(|l| l.message.clone())
            .collect::<Vec<_>>()
    };
    // the plan with the edit runs for one block before the move: the reference
    let ran_first = messages(256);
    assert!(
        ran_first.contains(&"level 30".to_string()),
        "the move reaches the running instance: {ran_first:?}"
    );
    // the move arrives before the edit's plan ran: the same callbacks, in the same order
    let raced = messages(0);
    assert_eq!(raced, ran_first, "the move is not folded into the restart");
    assert_eq!(
        raced.first().map(String::as_str),
        Some("init 0"),
        "{raced:?}"
    );
    // the edit alone moves nothing: no callback the person did not cause
    let (_, _, inst) = run_sim_counted(
        &before,
        &[(0, Act::T(TransportCommand::Play)), (4096, Act::P(edited))],
        16_384,
        256,
        256,
        1,
    );
    assert!(
        !inst[0].lines.iter().any(|l| l.message.starts_with("level")),
        "{:?}",
        inst[0].lines
    );
}

/// M3b criterion 2, named (M3b/T7): with KSP scripts running, the audio thread never
/// allocates (the test binary's `AllocDisabler` aborts on any allocation inside a simulated
/// device pull). Also in CI's release run (`cargo test -p ph-engine --release --lib`, debug
/// assertions on), which builds without Luau. Sequenced notes with `wait`, `random`, an added
/// note and an engine parameter; live notes; a control moved by a project edit
/// (`on ui_control`); a script restart (an instrument edit); a stop and a restart; two buffer
/// sizes and several graph threads.
#[test]
fn ksp_scripts_running_never_allocate_on_the_audio_thread() {
    const SRC: &str = "on init
    declare ui_knob $Level (0, 100, 1)
    declare $n
end on
on note
    inc($n)
    change_vol($EVENT_ID, -$Level * 100, 1)
    wait(2000)
    play_note($EVENT_NOTE + 7, random(40, 100), 0, -1)
end on
on release
    message(\"released \" & $EVENT_NOTE)
end on
on ui_control ($Level)
    set_engine_par($ENGINE_PAR_VOLUME, 500000 + $Level * 1000, 0, -1, -1)
    message(\"level \" & $Level)
end on
";
    let mut inst = inst_for(0);
    inst.controls
        .push(control("Level", ControlKind::Knob, 0.0, 100.0));
    let played = Played {
        notes: (0..8)
            .map(|k| {
                (
                    57 + (k * 5 % 12) as u8,
                    90,
                    k as u64 * 120,
                    k as u64 * 120 + 90,
                )
            })
            .collect(),
        ..Played::default()
    };
    let p = song(&inst, Some(SRC), &played);
    let moved = {
        let mut e = Edit::new(&p);
        e.set_control_value(InstrumentId(0), ControlId(0), 40.0)
            .unwrap();
        e.finish().0
    };
    let restarted = super::m3b_scripts::instrument_edit(&moved);
    let script = vec![
        (0, Act::T(TransportCommand::Play)),
        (8_192, Act::Preview(ChannelId(0), 64, 0.8, true)),
        (16_384, Act::Preview(ChannelId(0), 64, 0.0, false)),
        (20_480, Act::P(Arc::new(moved))),
        (32_768, Act::P(Arc::new(restarted))),
        (40_960, Act::T(TransportCommand::Stop)),
        (40_960 + 2048, Act::T(TransportCommand::Play)),
    ];
    for (buffer, threads) in [(256, 1), (64, 4)] {
        let (out, underruns, inst) = run_sim_counted(&p, &script, FRAMES, buffer, 256, threads);
        assert_eq!(underruns, 0, "buffer {buffer}");
        assert!(peak(&out[0]) > 0.01, "it plays: buffer {buffer}");
        assert!(inst[0].running, "{:?}", inst[0].lines);
        assert!(
            inst[0].lines.iter().all(|l| l.level != "error"),
            "{:?}",
            inst[0].lines
        );
    }
    // the move reached the script (read before the restart replaces the instance's log)
    let (_, _, inst) = run_sim_counted(&p, &script, 28_672, 256, 256, 1);
    assert!(
        inst[0].lines.iter().any(|l| l.message == "level 40"),
        "{:?}",
        inst[0].lines
    );
}
