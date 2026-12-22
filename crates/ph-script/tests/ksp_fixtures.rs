//! The 23 KSP fixtures (M3b/T1b, `tests/fixtures/ksp/`) through [`ScriptHost`]: each
//! header's `input:` is played, and the actions and log lines are checked against the
//! header's `expect:` (written out below as traces; times in ms at 48 kHz).
//!
//! These are the oracle tier. The engine tier (voices rendered from the sampler) is in
//! `ph-control/tests/golden.rs` (`ksp_*`).

use ph_script::host::Input;
use ph_script::ksp::{self, KspEngine};
use ph_script::*;
use std::collections::HashMap;

const SR: f64 = 48_000.0;
/// The 23 fixtures of M3b/T1b and the ones T5 added (24 on).
const FIXTURES: u32 = 31;

fn fixture(n: u32) -> (String, String) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ksp");
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|f| f.starts_with(&format!("{n:02}_")))
        .collect();
    names.sort();
    let f = &names[0];
    (f.clone(), std::fs::read_to_string(dir.join(f)).unwrap())
}

fn group(id: u32, name: &str) -> GroupInfo {
    GroupInfo {
        id,
        name: name.into(),
        volume_db: 0.0,
        filter: None,
        attack: 0.0,
        release: 0.0,
        modulators: Vec::new(),
    }
}

fn zone(id: u32, group: usize) -> ZoneInfo {
    ZoneInfo {
        id,
        group,
        keys: (0, 127),
        velocity: (1, 127),
        volume_db: 0.0,
        pan: 0.0,
    }
}

fn control(id: u32, name: &str, min: f32, max: f32, value: f32) -> ControlInfo {
    ControlInfo {
        id,
        name: name.into(),
        min,
        max,
        value,
    }
}

/// The instrument each fixture's header describes (one group `main` unless stated).
pub fn instrument(n: u32) -> InstrumentInfo {
    let mut i = InstrumentInfo {
        groups: vec![group(0, "main")],
        zones: vec![zone(0, 0)],
        ..InstrumentInfo::default()
    };
    match n {
        9 => {
            i.zones[0].volume_db = -3.0;
            i.zones[0].pan = -0.2;
        }
        12 => {
            i.groups = vec![group(0, "soft"), group(1, "medium"), group(2, "loud")];
            i.zones = vec![zone(0, 0), zone(1, 1), zone(2, 2)];
        }
        16 | 17 => {
            i.groups = vec![group(0, "body"), group(1, "noise")];
            i.zones = vec![zone(0, 0), zone(1, 1)];
        }
        19 => {
            i.controls = vec![
                // as the import makes them: at the declared values (M3b/T6)
                control(0, "Spread", 0.0, 100.0, 20.0),
                control(1, "Depth", -50.0, 50.0, 0.0),
                control(2, "Mode", 0.0, 2.0, 0.0),
                control(3, "Hold", 0.0, 1.0, 0.0),
                control(4, "Trigger", 0.0, 1.0, 0.0),
                control(5, "Info", 0.0, 0.0, 0.0),
            ];
        }
        20 => i.controls = vec![control(0, "Cut", 0.0, 1000.0, 450.0)],
        28 => {
            i.groups = vec![group(0, "a"), group(1, "b")];
            i.zones = vec![zone(0, 0), zone(1, 1)];
        }
        29 => {
            i.controls = vec![
                control(0, "Pick", 0.0, 1.0, 0.0),
                control(1, "Gain", 0.0, 10.0, 0.0),
                control(2, "Go", 0.0, 1.0, 0.0),
            ];
            i.persistent = vec![("Keep".into(), PersistentValue::Int(5))];
        }
        21 => {
            i.groups[0].filter = Some((1000.0, 0.0));
            i.groups[0].modulators = vec![("amp shape".into(), 0)];
        }
        _ => {}
    }
    i
}

/// The header's `input:` as stamped events (ms to frames; note ids from 1 in order).
pub fn input(src: &str, info: &InstrumentInfo) -> Vec<Stamped<ScriptEvent>> {
    let header = &src[..src.find('}').unwrap()];
    let Some(at) = header.find("input:") else {
        return Vec::new();
    };
    let end = header[at..].find("expect").map_or(header.len(), |e| at + e);
    let text = header[at + 6..end].replace(['\n', '(', ';'], ",");
    let mut out = Vec::new();
    let mut open: HashMap<u8, NoteId> = HashMap::new();
    let mut next = 1;
    for item in text.split(',') {
        let w: Vec<&str> = item.split_whitespace().collect();
        let Some(first) = w
            .iter()
            .position(|x| matches!(*x, "on" | "off" | "cc" | "ui"))
        else {
            continue;
        };
        let w = &w[first..];
        if w.len() < 3 || !w.iter().any(|x| x.starts_with('@')) {
            continue;
        }
        let ms: f64 = w
            .iter()
            .find(|x| x.starts_with('@'))
            .unwrap()
            .trim_start_matches('@')
            .parse()
            .unwrap();
        let time = (ms * SR / 1000.0).round() as u64;
        let ev = match w[0] {
            "on" => {
                let (k, v) = w[1].split_once('/').unwrap();
                let key: u8 = k.parse().unwrap();
                let vel: f32 = v.parse().unwrap();
                open.insert(key, next);
                next += 1;
                ScriptEvent::NoteOn {
                    id: next - 1,
                    key,
                    velocity: vel / 127.0,
                    pan: 0.0,
                    tune: 0.0,
                }
            }
            "off" => {
                let key: u8 = w[1].parse().unwrap();
                ScriptEvent::NoteOff {
                    id: open.remove(&key).unwrap(),
                    key,
                    velocity: 0.0,
                }
            }
            "cc" => {
                let (c, v) = w[1].split_once('=').unwrap();
                let v: f32 = v.parse().unwrap();
                ScriptEvent::Controller {
                    controller: c.parse().unwrap(),
                    value: v / 127.0,
                }
            }
            "ui" => {
                let (c, v) = w[1].trim_start_matches('$').split_once('=').unwrap();
                let id = info.controls.iter().find(|x| x.name == c).unwrap().id;
                ScriptEvent::Control {
                    control: id,
                    value: v.parse().unwrap(),
                }
            }
            _ => continue,
        };
        out.push(Stamped { time, item: ev });
    }
    out.sort_by_key(|e| e.time);
    out
}

pub fn cfg() -> HostConfig {
    HostConfig {
        sample_rate: SR,
        seed: script_seed(7),
        budget: Budget::default(),
    }
}

pub struct Played {
    pub actions: Vec<Stamped<ScriptAction>>,
    pub log: Vec<LogLine>,
    pub host: ScriptHost,
}

/// Plays `events` with a horizon every `step` frames up to 2 s.
pub fn play_with(
    src: &str,
    info: &InstrumentInfo,
    events: &[Stamped<ScriptEvent>],
    step: u64,
    budget: Budget,
) -> Played {
    let engine: Box<dyn ScriptEngine> = match KspEngine::new(src) {
        Ok(e) => Box::new(e),
        Err(e) => panic!("does not compile: {e}"),
    };
    let mut c = cfg();
    c.budget = budget;
    let mut host = ScriptHost::with_instrument(engine, c, Some(info));
    let mut actions = Vec::new();
    let mut k = 0;
    let mut t = 0;
    while t < 96_000 {
        t += step;
        while k < events.len() && events[k].time < t {
            host.input(Input::Event(events[k]), &mut actions);
            k += 1;
        }
        host.input(Input::Horizon(t), &mut actions);
    }
    let log = host.take_log();
    Played { actions, log, host }
}

fn play(n: u32) -> (String, Played) {
    let (name, src) = fixture(n);
    let info = instrument(n);
    let ev = input(&src, &info);
    (name, play_with(&src, &info, &ev, 256, Budget::default()))
}

fn ms(t: SampleTime) -> String {
    let v = t as f64 * 1000.0 / SR;
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn id(n: NoteId) -> String {
    if n & SCRIPT_NOTE_BIT != 0 {
        format!("s{}", n & !SCRIPT_NOTE_BIT)
    } else {
        format!("n{n}")
    }
}

fn num(v: f32) -> String {
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

/// One line per action.
pub fn trace(actions: &[Stamped<ScriptAction>]) -> Vec<String> {
    actions
        .iter()
        .map(|a| {
            let t = ms(a.time);
            match a.item {
                ScriptAction::NoteOn {
                    id: n,
                    key,
                    velocity,
                    tune,
                    volume,
                    pan,
                    groups,
                } => {
                    let mut s = format!(
                        "@{t} on {key} v{} {}",
                        (velocity * 127.0).round() as i32,
                        id(n)
                    );
                    if tune != 0.0 {
                        s += &format!(" tune {}", num(tune));
                    }
                    if volume != 0.0 {
                        s += &format!(" vol {}", num(volume));
                    }
                    if pan != 0.0 {
                        s += &format!(" pan {}", num(pan));
                    }
                    if groups != ALL_GROUPS {
                        s += &format!(" groups {:b}", groups & 0xff);
                    }
                    s
                }
                ScriptAction::NoteOff { id: n, key, .. } => format!("@{t} off {key} {}", id(n)),
                ScriptAction::Tune {
                    id: n,
                    semitones,
                    relative,
                } => format!(
                    "@{t} tune {} {}{}",
                    id(n),
                    num(semitones),
                    if relative { " rel" } else { "" }
                ),
                ScriptAction::Volume {
                    id: n,
                    db,
                    relative,
                } => format!(
                    "@{t} vol {} {}{}",
                    id(n),
                    num(db),
                    if relative { " rel" } else { "" }
                ),
                ScriptAction::Pan {
                    id: n,
                    pan,
                    relative,
                } => format!(
                    "@{t} pan {} {}{}",
                    id(n),
                    num(pan),
                    if relative { " rel" } else { "" }
                ),
                ScriptAction::GroupParam {
                    group,
                    param,
                    value,
                } => format!("@{t} group {group} {param:?} {}", num(value)),
                ScriptAction::ZoneParam { zone, param, value } => {
                    format!("@{t} zone {zone} {param:?} {}", num(value))
                }
                ScriptAction::Control { control, value } => {
                    format!("@{t} control {control} {}", num(value))
                }
            }
        })
        .collect()
}

pub fn log_lines(log: &[LogLine]) -> Vec<String> {
    log.iter()
        .map(|l| {
            let lv = match l.level {
                LogLevel::Info => "info",
                LogLevel::Warning => "warn",
                LogLevel::Error => "error",
            };
            match l.line {
                Some(n) => format!("@{} {lv} L{n} {}", ms(l.time), l.message),
                None => format!("@{} {lv} {}", ms(l.time), l.message),
            }
        })
        .collect()
}

fn check(n: u32, actions: &[&str], log: &[&str]) {
    let (name, p) = play(n);
    let a = trace(&p.actions);
    let l = log_lines(&p.log);
    assert_eq!(a, actions, "{name}: actions\n{a:#?}\nlog\n{l:#?}");
    assert_eq!(l, log, "{name}: log\n{l:#?}");
    assert_eq!(p.host.overruns(), 0, "{name}");
    assert!(p.host.running(), "{name}: the script stopped");
}

/// Every fixture gives the same actions however the input is cut into blocks.
#[test]
fn every_fixture_plays_the_same_at_every_block_size() {
    for n in 1..=FIXTURES {
        let (name, src) = fixture(n);
        let info = instrument(n);
        let ev = input(&src, &info);
        let a = play_with(&src, &info, &ev, 64, Budget::default());
        let b = play_with(&src, &info, &ev, 1000, Budget::default());
        let c = play_with(&src, &info, &ev, 4096, Budget::default());
        assert_eq!(a.actions, b.actions, "{name}");
        assert_eq!(a.actions, c.actions, "{name}");
        assert_eq!(log_lines(&a.log), log_lines(&c.log), "{name}");
    }
}

#[test]
fn f01_declare_and_init() {
    check(
        1,
        &[],
        &[
            "@0 info L20 7 -3 0.25 harp",
            "@0 info L21 4 4 4 9",
            "@0 info L22 lute 12",
        ],
    );
}

#[test]
fn f02_integer_maths() {
    check(
        2,
        &[],
        &[
            "@0 info L18 17 3 42 2 1",
            "@0 info L19 -2 -2",
            "@0 info L20 12 14 2 -6",
            "@0 info L21 40 2 5 -1 1 0",
            "@0 info L23 11",
            "@0 info L26 9",
            "@0 error L27 division by zero; the result is 0 (line 27)",
            "@0 info L27 0",
        ],
    );
}

#[test]
fn f03_real_maths() {
    check(
        3,
        &[],
        &[
            "@0 info L14 3 3 -2",
            "@0 info L15 4.0 2.0 3.0",
            "@0 info L16 8.0 3.0 0.5",
            "@0 info L18 1",
        ],
    );
}

#[test]
fn f04_transpose_change_note() {
    check(
        4,
        &[
            "@0 on 62 v90 n1",
            "@400 off 62 n1",
            "@500 on 73 v50 n2",
            "@900 off 73 n2",
        ],
        &["@0 info L8 62", "@500 info L8 73"],
    );
}

#[test]
fn f05_fixed_velocity() {
    check(
        5,
        &[
            "@0 on 48 v64 n1",
            "@200 off 48 n1",
            "@250 on 50 v64 n2",
            "@450 off 50 n2",
        ],
        &["@0 info L8 64", "@250 info L8 64"],
    );
}

#[test]
fn f06_add_fifth_play_note() {
    check(
        6,
        &[
            "@0 on 55 v80 n1",
            "@0 on 62 v70 s0",
            "@600 off 55 n1",
            "@600 off 62 s0",
        ],
        &[],
    );
}

#[test]
fn f07_ghost_filter_echo() {
    check(
        7,
        &[
            "@200 on 62 v100 n2",
            "@280 on 50 v50 s0",
            "@400 off 50 s0",
            "@600 off 62 n2",
        ],
        &[],
    );
}

#[test]
fn f08_tune_modes() {
    check(
        8,
        &[
            "@0 on 60 v100 n1 tune 0.5",
            "@100 tune n1 -0.2",
            "@200 tune n1 0.8",
            "@500 off 60 n1",
        ],
        &[],
    );
}

#[test]
fn f09_vol_pan_modes() {
    // the sampler adds the zone's own -3 dB and pan -0.2 to these offsets: mode 0 cancels
    // them (-6 + 3 = -3 sent, pan 0.3 + 0.2 = 0.5 sent), mode 2 keeps them
    check(
        9,
        &[
            "@0 on 60 v100 n1 vol -3 pan 0.5",
            "@100 vol n1 -1",
            "@100 pan n1 0.4",
            "@200 vol n1 -6",
            "@200 pan n1 0.3",
            "@400 off 60 n1",
        ],
        &[],
    );
}

#[test]
fn f10_octave_double_release() {
    check(
        10,
        &[
            "@0 on 48 v90 n1",
            "@0 on 60 v90 s0",
            "@100 on 55 v70 n2",
            "@100 on 67 v70 s1",
            "@300 off 48 n1",
            "@300 off 60 s0",
            "@500 off 55 n2",
            "@500 off 67 s1",
        ],
        &["@300 info L18 short 300", "@500 info L20 long 400"],
    );
}

#[test]
fn f11_ratchet_loop() {
    check(
        11,
        &[
            "@0 on 72 v100 s0",
            "@40 off 72 s0",
            "@60 on 72 v80 s1",
            "@100 off 72 s1",
            "@120 on 72 v60 s2",
            "@160 off 72 s2",
        ],
        &[],
    );
}

#[test]
fn f12_select_layers() {
    check(
        12,
        &[
            "@0 on 60 v20 n1 groups 1",
            "@100 off 60 n1",
            "@200 on 60 v80 n2 groups 10",
            "@300 off 60 n2",
            "@400 on 60 v120 n3 groups 100",
            "@500 off 60 n3",
        ],
        &[],
    );
}

#[test]
fn f13_functions() {
    check(
        13,
        &[
            "@0 on 40 v100 n1",
            "@100 off 40 n1",
            "@200 on 70 v100 n2",
            "@300 off 70 n2",
        ],
        &["@0 info L28 low 52", "@200 info L28 high 70"],
    );
}

#[test]
fn f14_event_pars() {
    check(
        14,
        &["@0 on 72 v101 n1 vol -1.5", "@300 off 72 n1"],
        &["@0 info L11 72 101 5 72", "@0 info L12 -1"],
    );
}

#[test]
fn f15_marks() {
    check(
        15,
        &[
            "@0 on 60 v100 n1",
            "@10 on 61 v100 n2",
            "@100 tune n2 0.25",
            "@400 off 60 n1",
            "@400 off 61 n2",
        ],
        &[],
    );
}

#[test]
fn f16_group_by_name() {
    check(
        16,
        &["@0 on 50 v90 n1 groups 1", "@200 off 50 n1"],
        &["@0 info L12 1", "@0 info L14 missing"],
    );
}

#[test]
fn f17_find_group_legacy() {
    check(
        17,
        &["@0 on 50 v90 n1 groups 1", "@200 off 50 n1"],
        &[
            "@0 warn L11 find_group() is deprecated (Kontakt 7.1): it returns 0 when no group has the name; use get_group_idx() (line 11)",
            "@0 info L13 1 0",
        ],
    );
}

#[test]
fn f18_controller_swell() {
    check(
        18,
        &[
            "@0 on 60 v100 n1",
            "@0 on 64 v100 n2",
            "@100 vol n1 -24",
            "@100 vol n2 -24",
            "@200 vol n1 0",
            "@200 vol n2 0",
            "@400 off 60 n1",
            "@400 off 64 n2",
        ],
        &["@100 info L8 1", "@200 info L8 1", "@250 info L8 7"],
    );
}

#[test]
fn f19_ui_widgets() {
    check(
        19,
        &["@100 on 60 v100 n1 pan 0.3", "@300 off 60 n1"],
        &[
            "@0 info L34 spread 30",
            "@10 info L37 mode 20",
            "@20 info L40 hold 1",
            "@30 info L43 trigger",
        ],
    );
}

#[test]
fn f19_widgets_seam_and_persistence() {
    let (_, src) = fixture(19);
    let info = instrument(19);
    let w = ksp::declared_widgets(&src, &info).unwrap();
    let kinds: Vec<(&str, &str)> = w.iter().map(|w| (w.name.as_str(), w.kind)).collect();
    assert_eq!(
        kinds,
        [
            ("Spread", "knob"),
            ("Depth", "slider"),
            ("Mode", "menu"),
            ("Hold", "switch"),
            ("Trigger", "button"),
            ("Info", "label")
        ]
    );
    assert_eq!(
        (w[0].min, w[0].max, w[0].ratio, w[0].default, w[0].value),
        (0, 100, 10, 20, 20)
    );
    assert_eq!(w[0].unit, 3, "$KNOB_UNIT_PERCENT");
    assert_eq!((w[1].min, w[1].max), (-50, 50));
    assert_eq!(
        w[2].menu,
        [
            ("Narrow".to_string(), 0),
            ("Wide".to_string(), 10),
            ("Huge".to_string(), 20)
        ]
    );
    assert_eq!(w[5].size, Some((2, 1)));
    assert_eq!(w[5].text, "ready", "set by on persistence_changed");
    assert!(w[0].persistent && w[2].persistent && w[3].persistent && !w[1].persistent);
    assert!(!w[4].automatable, "buttons cannot be automated");
    assert_eq!(w[0].control, Some(0));

    // play the header's input, then reopen with what was written back
    let ev = input(&src, &info);
    let mut p = play_with(&src, &info, &ev, 256, Budget::default());
    let saved = p.host.take_persistent().expect("written back").values;
    assert_eq!(
        saved,
        [
            ("Spread".to_string(), PersistentValue::Int(30)),
            ("Mode".to_string(), PersistentValue::Int(20)),
            ("Hold".to_string(), PersistentValue::Int(1)),
        ]
    );
    let mut reopened = info.clone();
    reopened.persistent = saved.clone();
    // the model's controls kept the moves (Mode's value is the entry's index), and the
    // user left Depth at 25
    for (c, v) in [(0, 30.0), (1, 25.0), (2, 2.0), (3, 1.0)] {
        reopened.controls[c].value = v;
    }
    let w = ksp::declared_widgets(&src, &reopened).unwrap();
    let v: Vec<i32> = w.iter().map(|w| w.value).collect();
    assert_eq!(
        v[..4],
        [30, 25, 20, 1],
        "Depth is not persistent: it takes its control's saved value (M3b/T6)"
    );
    // a bound widget is its control, persistent or not: a stale saved value never moves it
    reopened.controls[0].value = 70.0;
    let w = ksp::declared_widgets(&src, &reopened).unwrap();
    assert_eq!(w[0].value, 70);
    // without its control, the saved value restores the widget
    let mut unbound = info.clone();
    unbound.persistent = saved;
    unbound.controls.clear();
    let w = ksp::declared_widgets(&src, &unbound).unwrap();
    let v: Vec<i32> = w.iter().map(|w| w.value).collect();
    assert_eq!(v[..4], [30, 0, 20, 1]);
    // with nothing saved, every widget takes its control's value, not its declaration
    let mut fresh = info.clone();
    fresh.controls[0].value = 55.0;
    fresh.controls[1].value = -7.0;
    fresh.controls[1].max = 500.0;
    let w = ksp::declared_widgets(&src, &fresh).unwrap();
    assert_eq!((w[0].value, w[1].value), (55, -7));
    fresh.controls[1].value = 400.0;
    let w = ksp::declared_widgets(&src, &fresh).unwrap();
    assert_eq!(w[1].value, 50, "clamped to the widget's range");
}

#[test]
fn f20_control_pars() {
    check(
        20,
        &[],
        &[
            "@0 warn L25 unsupported, skipped: $CONTROL_PAR_PICTURE (line 25)",
            "@0 info L20 0 1000 450",
            "@0 info L21 Cutoff",
            "@0 info L23 first id ok",
            "@0 warn L25 unsupported: $CONTROL_PAR_PICTURE (line 25)",
            "@0 info L28 moved 0",
        ],
    );
    let (_, src) = fixture(20);
    let w = ksp::declared_widgets(&src, &instrument(20)).unwrap();
    assert_eq!((w[0].default, w[0].value), (600, 450));
    assert_eq!(
        (w[0].label.as_str(), w[0].automation_name.as_str()),
        ("450 Hz", "Cutoff")
    );
}

#[test]
fn f21_engine_pars() {
    check(
        21,
        &[
            "@0 group 0 Volume 0",
            "@0 group 0 Volume -30",
            "@0 group 0 Pan 0.5",
            "@0 group 0 Tune 0",
            "@0 group 0 Cutoff 20000",
            "@0 group 0 Resonance 0",
            "@0 group 0 Attack 0",
            "@0 group 0 Release 0.157",
            "@0 on 60 v100 n1",
            "@500 off 60 n1",
        ],
        &["@0 info L21 found", "@0 info L25 630000"],
    );
}

#[test]
fn f22_unsupported_builtins() {
    check(
        22,
        &["@0 on 60 v100 n1", "@200 off 60 n1"],
        &[
            "@0 warn L15 unsupported, skipped: ui_table (line 15), ui_xy (line 16), load_array (line 17), set_controller (line 21), on pgs_changed (line 23), pgs_set_key_val (line 24)",
            "@0 warn L15 unsupported: ui_table (line 15)",
            "@0 warn L16 unsupported: ui_xy (line 16)",
            "@0 warn L17 unsupported: load_array (line 17)",
            "@0 info L18 after",
            "@0 warn L21 unsupported: set_controller (line 21)",
        ],
    );
}

#[test]
fn f23_unsupported_engine_par() {
    check(
        23,
        &["@0 group 0 Tune 7.2", "@0 on 60 v100 n1", "@200 off 60 n1"],
        &[
            "@0 warn L8 unsupported, skipped: $ENGINE_PAR_FORMANT_TALK (line 8), $ENGINE_PAR_SEND_EFFECT_TYPE (line 9)",
            "@0 warn L8 unsupported: $ENGINE_PAR_FORMANT_TALK (line 8)",
            "@0 warn L9 unsupported: $ENGINE_PAR_SEND_EFFECT_TYPE (line 9)",
        ],
    );
}

#[test]
fn f24_random_wait() {
    let (name, p) = play(24);
    let a = trace(&p.actions);
    // the note itself, then three seeded notes 100 ms apart, each 50 ms long
    assert_eq!(a.len(), 8, "{name}: {a:#?}");
    assert_eq!(a[0], "@0 on 60 v100 n1");
    let mut keys = Vec::new();
    for (k, t) in [(1usize, 0u32), (3, 100), (5, 200)] {
        let ScriptAction::NoteOn { key, velocity, .. } = p.actions[k].item else {
            panic!("{a:#?}")
        };
        assert_eq!(ms(p.actions[k].time), t.to_string());
        assert!((60..=72).contains(&key), "{key}");
        assert_eq!((velocity * 127.0).round(), 90.0);
        assert!(
            matches!(p.actions[k + 1].item, ScriptAction::NoteOff { key: k2, .. } if k2 == key)
        );
        assert_eq!(ms(p.actions[k + 1].time), (t + 50).to_string());
        keys.push(key);
    }
    // a different seed picks other notes; the same seed the same ones
    let (_, again) = play(24);
    assert_eq!(again.actions, p.actions);
    let (_, src) = fixture(24);
    let info = instrument(24);
    let ev = input(&src, &info);
    let other = {
        let engine = Box::new(KspEngine::new(&src).unwrap());
        let mut c = cfg();
        c.seed = script_seed(8);
        let mut h = ScriptHost::with_instrument(engine, c, Some(&info));
        let mut out = Vec::new();
        for e in &ev {
            h.input(Input::Event(*e), &mut out);
        }
        h.input(Input::Horizon(96_000), &mut out);
        out
    };
    assert_ne!(other, p.actions, "the seed decides: {keys:?}");
}

#[test]
fn f25_overrun() {
    let (name, src) = fixture(25);
    let info = instrument(25);
    let ev = input(&src, &info);
    let p = play_with(
        &src,
        &info,
        &ev,
        256,
        Budget {
            interrupts: 10_000,
            ..Budget::default()
        },
    );
    assert_eq!(
        trace(&p.actions),
        ["@0 on 60 v100 n1", "@200 off 60 n1"],
        "{name}"
    );
    assert_eq!(
        log_lines(&p.log),
        [
            "@0 error the note callback ran past its budget of 10000 interrupt points and was stopped; what it did is dropped",
            "@300 info L13 still here",
        ]
    );
    assert_eq!(p.host.overruns(), 1);
    assert!(p.host.running());
}

#[test]
fn f26_sustain_pedal() {
    check(26, &["@10 on 60 v100 n1", "@300 off 60 n1"], &[]);
}

/// A script that does not compile: one error with its line, the script stops, and notes
/// play unscripted.
#[test]
fn a_compile_error_has_its_line_and_the_instrument_plays_unscripted() {
    let src = "on init\n    declare $x\nend on\non note\n    $x := 1.5\nend on\n";
    let engine = ksp::create(src).unwrap();
    let mut h = ScriptHost::with_instrument(engine, cfg(), Some(&instrument(0)));
    let mut out = Vec::new();
    let ev = Stamped {
        time: 0,
        item: ScriptEvent::NoteOn {
            id: 1,
            key: 60,
            velocity: 0.5,
            pan: 0.0,
            tune: 0.0,
        },
    };
    h.input(Input::Event(ev), &mut out);
    h.input(Input::Horizon(1000), &mut out);
    let log = h.take_log();
    let err = log.iter().find(|l| l.level == LogLevel::Error).unwrap();
    assert_eq!(err.line, Some(5), "{log:#?}");
    assert!(
        err.message.contains("does not compile") && err.message.contains("(line 5)"),
        "{}",
        err.message
    );
    assert!(!h.running());
    assert_eq!(trace(&out), ["@0 on 60 v64 n1"]);
}

/// An `on init` that fails never writes the defaults over the saved values.
#[test]
fn a_failed_init_writes_nothing_back() {
    let src = "on init\n    declare $keep\n    make_persistent($keep)\n    $keep := 5\n    while (1 = 1)\n    end while\nend on\n";
    let mut info = instrument(0);
    info.persistent = vec![("keep".into(), PersistentValue::Int(42))];
    let engine = Box::new(KspEngine::new(src).unwrap());
    let mut c = cfg();
    c.budget.interrupts = 1000;
    let mut h = ScriptHost::with_instrument(engine, c, Some(&info));
    let mut out = Vec::new();
    h.input(Input::Horizon(1000), &mut out);
    assert_eq!(h.take_persistent(), None);
}

/// Long operator chains are refused with their line, not a stack overflow.
#[test]
fn a_very_long_expression_is_a_compile_error() {
    let chain = vec!["1"; 5000].join(" + ");
    let src = format!("on init\n    declare $x\n    $x := {chain}\nend on\n");
    let e = KspEngine::new(&src).err().unwrap();
    assert_eq!(e.line, 3);
    assert!(
        e.message.contains("more than 400 operators"),
        "{}",
        e.message
    );
    let nested = format!("{}1{}", "(".repeat(5000), ")".repeat(5000));
    let src = format!("on init\n    declare $x\n    $x := {nested}\nend on\n");
    assert_eq!(KspEngine::new(&src).err().unwrap().line, 3);
}

#[test]
fn f27_maths_builtins() {
    check(
        27,
        &[],
        &[
            "@0 info L12 2.718282 8.0 0.0 3.0 2.0 3.0",
            "@0 info L13 1.0 0.0 0.0 1.570796 0.0 0.785398",
            "@0 info L14 3.141593 2.718282 1 64",
            "@0 info L16 2.5 1 0",
            "@0 info L18 -1.5 1.0",
        ],
    );
}

#[test]
fn f28_event_builtins() {
    check(
        28,
        &["@10 on 60 v100 n1", "@20 on 64 v90 n2", "@110 off 60 n1"],
        &[
            "@0 info L12 touched 1",
            "@0 info L14 bend 1",
            "@10 info L19 held 1 1 127 0 2 0",
            "@20 info L22 par 7 7",
            "@110 info L27 rel 0 0 100",
        ],
    );
}

#[test]
fn f29_ui_builtins() {
    check(
        29,
        &[],
        &[
            "@0 info L26 type 3 items 2 sel 0 id Pick",
            "@0 info L27 hide 1 x 40 tag 9 label Lo",
            "@0 info L28 auto 0 1",
            "@0 info L30 uptime 0 timer 0",
            "@0 info L31 saved 5",
            "@0 info L35 ui 32769 32769",
            "@0 info L39 picked 1 cb ok",
        ],
    );
}

#[test]
fn f30_preprocessor() {
    check(
        30,
        &[],
        &[
            "@0 warn L8 approximated: preprocessor conditions are evaluated once at load: SET_CONDITION (line 8), USE_CODE_IF (line 9), END_USE_CODE (line 11), USE_CODE_IF_NOT (line 12), RESET_CONDITION (line 15)",
            "@0 info L10 fast",
            "@0 info L17 plain",
        ],
    );
}

#[test]
fn f31_remaining_builtins() {
    check(
        31,
        &["@0 on 62 v80 n1 tune 0.5 pan 0.25", "@100 off 62 n1"],
        &[
            "@0 warn L15 real_to_int() is deprecated (Kontakt 7.1); it works as int() (line 15)",
            "@0 warn L15 int_to_real() is deprecated (Kontakt 7.1); it works as real() (line 15)",
            "@0 info L15 3 2.0",
            "@0 info L19 or xor not",
            "@0 info L29 help Hint short Sh auto 12 text Title none ok",
            "@0 info L35 pos 10 20 300 40 unit 3",
            "@0 info L38 zone -1 pos 0 ch 0",
            "@0 info L43 ev -1 50000 250 9 1",
            "@100 info L46 rel 0 zone 0 pos 100000",
        ],
    );
}

/// Every row of `docs/parity/ksp.md` whose name is one command, callback, widget or
/// variable agrees with the engine: supported and approximated rows are built in, logged
/// rows are known names that compile as unsupported.
#[test]
fn parity_rows_match_the_engine() {
    use ksp::names;
    let doc = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/parity/ksp.md"),
    )
    .unwrap();
    let mut checked = 0;
    let mut wrong = Vec::new();
    for row in doc.lines().filter(|l| l.starts_with("| `")) {
        let cells: Vec<&str> = row.split('|').map(str::trim).collect();
        let name = cells[1].trim_matches('`');
        // preprocessor lines are checked by f30
        if name.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            continue;
        }
        let result = cells[6];
        let supported = result.starts_with("supported") || result.starts_with("approximated");
        assert!(supported || result.starts_with("logged"), "{row}");
        let is = if let Some(cb) = name.strip_prefix("on ") {
            if cb.contains(' ') {
                continue;
            }
            Some(names::CALLBACKS.contains(&cb))
        } else if let Some(cmd) = name.strip_suffix("()") {
            if !cmd.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            let known = ksp::k8::K8_COMMANDS.contains(&cmd) || names::sig_of(cmd).is_some();
            assert!(
                known,
                "{name} is neither supported nor a known unsupported command"
            );
            Some(names::sig_of(cmd).is_some())
        } else if let Some(w) = name.strip_prefix("ui_") {
            if !w.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            assert!(
                names::WIDGETS.contains(&w) || names::UNSUPPORTED_WIDGETS.contains(&w),
                "{name}"
            );
            Some(names::WIDGETS.contains(&w))
        } else if let Some(prefix) = name.chars().next().filter(|c| "$%~".contains(*c)) {
            let n = name[1..].trim_end_matches("[]");
            if !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            let built = names::builtin_var(prefix, n).is_some()
                || names::builtin_array(prefix, n).is_some()
                || names::constant(prefix, n).is_some();
            if !built {
                assert!(names::unsupported_var(prefix, n), "{name} is not logged");
            }
            Some(built)
        } else {
            None
        };
        if let Some(is) = is {
            checked += 1;
            if is != supported {
                wrong.push(format!(
                    "{name}: parity says {result:?}, the engine {}",
                    if is { "supports it" } else { "logs it" }
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(checked > 250, "{checked} rows checked");
}
