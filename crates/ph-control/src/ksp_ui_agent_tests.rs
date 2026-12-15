//! M3b/T6 Part B through a running engine: a KSP script's widgets become instrument
//! controls; moving them runs `on ui_control` from an agent, from a person (the panel sends
//! the same `sampler.control_set` as `Caller::human()`) and from automation, live and offline
//! alike; the controls, their values and what the script made persistent survive a save
//! and a reopen (persistent values are written by the save itself, without an undo step);
//! and an instrument edit that restarts the script leaves every bound widget at its
//! control's value.
//!
//! No wall-clock sleeps decide anything: every wait polls `sampler.script_log` for a line.

use super::*;
use ph_commands::{Author, Grant, Scope, UndoMode};
use ph_core::{ControlId, ControlKind, InstrumentId};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn studio(dir: &Path, project: Project) -> Studio {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    Studio::start(
        StudioConfig {
            project_dir: dir.to_path_buf(),
            assets_dir: assets,
            library_roots: vec![],
            exports_dir: None,
            projects_dir: None,
            engine: EngineConfig::default(),
            audio: AudioMode::Silent,
            plugins: Default::default(),
        },
        project,
    )
    .unwrap()
}

fn call(a: &Agent, tool: &str, args: Value) -> Value {
    let out = a.call("claude", tool, args.clone());
    assert!(!out.is_error, "{tool} {args}: {:?}", out.blocks);
    out.value().unwrap_or(Value::Null)
}

fn run(a: &Agent, id: &str, params: Value) -> Value {
    call(a, "run", json!({ "id": id, "params": params }))["results"][0]["result"].clone()
}

/// Reads `sampler.script_log` until `done` holds, for at most 20 s.
fn log_until(a: &Agent, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        let l = run(a, "sampler.script_log", json!({ "instrument": 0 }));
        if done(&l) {
            return l;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "{what}: {l}");
        std::thread::yield_now();
    }
}

/// Waits for a log line containing `text`.
fn logged(a: &Agent, text: &str) -> Value {
    log_until(a, text, |l| l["instances"].to_string().contains(text))
}

fn tone(path: &Path) {
    let x: Vec<f32> = (0..48_000)
        .map(|i| (i as f32 * 220.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.3)
        .collect();
    ph_formats::encode::write_wav(path, &[x], 48_000, ph_formats::encode::WavFormat::Float32)
        .unwrap();
}

/// One sustained zone over the whole keyboard.
fn write_sfz(dir: &Path) -> std::path::PathBuf {
    let lib = dir.join("incoming/tone");
    std::fs::create_dir_all(&lib).unwrap();
    tone(&lib.join("a.wav"));
    let sfz = lib.join("tone.sfz");
    std::fs::write(
        &sfz,
        "<region> sample=a.wav lokey=0 hikey=127 pitch_keycenter=57\n",
    )
    .unwrap();
    sfz
}

/// A knob whose `on ui_control` turns the notes down (by 0.4 dB a step) and counts the
/// moves, a menu, and a persistent count of the instances the script ran in (set by the
/// script itself, in `on persistence_changed`, after the saved value is restored).
const LEVEL: &str = "on init
    declare ui_knob $Level (0, 100, 1)
    declare ui_menu $Shape
    add_menu_item($Shape, \"Soft\", 5)
    add_menu_item($Shape, \"Hard\", 9)
    declare $quiet
    declare $moves
    declare $runs
    make_persistent($runs)
end on
on persistence_changed
    inc($runs)
    message(\"start level \" & $Level & \" shape \" & $Shape & \" runs \" & $runs)
end on
on ui_control ($Level)
    $quiet := $Level
    inc($moves)
    message(\"level \" & $Level & \" moves \" & $moves)
end on
on note
    change_vol($EVENT_ID, -$quiet * 400, 1)
end on
";

/// Imports the tone, applies [`LEVEL`]; returns (channel, Level's id, Shape's id).
fn scripted(a: &Agent, dir: &Path) -> (Value, u64, u64) {
    let sfz = write_sfz(dir);
    let r = run(
        a,
        "sampler.import",
        json!({ "path": sfz.to_string_lossy() }),
    );
    let out = run(
        a,
        "sampler.script_set",
        json!({ "instrument": 0, "language": "ksp", "source": LEVEL }),
    );
    assert_eq!(
        out["controls"]["created"],
        json!(["Level", "Shape"]),
        "{out}"
    );
    let v = call(a, "get_state", json!({ "view": "controls" }));
    let id = |name: &str| {
        v["instruments"][0]["controls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("{name}: {v}"))["id"]
            .as_u64()
            .unwrap()
    };
    (r["channel"].clone(), id("Level"), id("Shape"))
}

fn assets(dir: &Path) -> ph_engine::assets::FileResolver {
    ph_engine::assets::FileResolver::new()
        .with_project_dir(dir)
        .with_assets_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"))
}

fn offline(p: &Project, dir: &Path) -> Vec<Vec<f32>> {
    ph_engine::render_offline_with(
        p,
        &ph_engine::RenderSettings {
            mode: ph_engine::PlayMode::Song,
            range: None,
            sample_rate: 48_000,
            quality: ph_node::Quality::Live,
            include_tail: false,
            block_frames: 256,
        },
        &assets(dir),
        None,
    )
    .unwrap()
    .channels
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |m, v| m.max(v.abs()))
}

fn simulated(dir: &Path) -> (ph_engine::Engine, ph_engine::SimulatedDevice) {
    ph_engine::Engine::start_simulated(
        EngineConfig {
            sample_rate: 48_000,
            buffer_frames: 256,
            ..EngineConfig::default()
        },
        Arc::new(assets(dir)),
    )
    .unwrap()
}

/// Pulls blocks from a simulated engine until its script log has a line with `text`.
fn heard(engine: &ph_engine::Engine, dev: &mut ph_engine::SimulatedDevice, text: &str) {
    let t = Instant::now();
    loop {
        let lines: Vec<String> = engine
            .script_instances()
            .iter()
            .flat_map(|i| i.lines.iter().map(|l| l.message.clone()))
            .collect();
        if lines.iter().any(|l| l.contains(text)) {
            return;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "{text}: {lines:?}");
        dev.pull(256);
        std::thread::yield_now();
    }
}

#[test]
fn ksp_controls_run_on_ui_control_from_an_agent_a_person_and_automation() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path(), Project::empty("ksp ui"));
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let (ch, level, _) = scripted(&a, dir.path());
    logged(&a, "start level 0 shape 5 runs 1");

    // an engine on a simulated device plays what the session holds after each move
    let (engine, mut dev) = simulated(dir.path());
    engine
        .set_project(s.handle().session.project().unwrap())
        .unwrap();
    engine.transport(ph_engine::TransportCommand::Play);
    heard(&engine, &mut dev, "start level 0 shape 5");
    // an agent moves the knob
    run(
        &a,
        "sampler.control_set",
        json!({ "instrument": 0, "control": level, "value": 30 }),
    );
    engine
        .set_project(s.handle().session.project().unwrap())
        .unwrap();
    heard(&engine, &mut dev, "level 30 moves 1");
    // a person: the panel sends this request as the human caller
    s.handle()
        .execute(
            &Caller::human(),
            Request::new(
                "sampler.control_set",
                json!({ "instrument": 0, "control": level, "value": 0 }),
            ),
        )
        .unwrap();
    engine
        .set_project(s.handle().session.project().unwrap())
        .unwrap();
    heard(&engine, &mut dev, "level 0 moves 2");
    drop(engine);

    // automation: one note a bar for four bars, the knob automated up to 100 before the first
    let pat =
        call(&a, "add_pattern", json!({ "name": "Notes" }))["results"][0]["result"]["pattern"]
            .clone();
    let bar = 4 * 960u64;
    let notes: Vec<Value> = (0..4u64)
        .map(|b| json!({ "key": 57, "start": b * bar + 960, "length": 960 }))
        .collect();
    call(
        &a,
        "add_notes",
        json!({ "pattern": pat, "channel": ch, "notes": notes }),
    );
    call(
        &a,
        "add_clip",
        json!({ "track": 0, "pattern": pat, "start": 0 }),
    );
    let plain = offline(&s.handle().session.project().unwrap(), dir.path());
    call(
        &a,
        "add_automation",
        json!({ "target": format!("channel/{ch}/param/ctl.{level}"), "start": 0,
                "length": 4 * bar, "track": 1,
                "points": [{ "tick": 0, "value": 0.0 }, { "tick": 480, "value": 100.0 },
                           { "tick": 4 * bar - 1, "value": 100.0 }] }),
    );
    let project = s.handle().session.project().unwrap();
    let automated = offline(&project, dir.path());
    assert!(peak(&plain[0]) > 0.05, "it sounds: {}", peak(&plain[0]));
    assert!(
        peak(&automated[0]) < peak(&plain[0]) * 0.05,
        "offline, the automated knob ran on ui_control: 40 dB down ({} vs {})",
        peak(&automated[0]),
        peak(&plain[0])
    );

    // live, on a simulated device at the same block size: the same bits
    let (engine, mut dev) = simulated(dir.path());
    engine.set_project(project.clone()).unwrap();
    engine.transport(ph_engine::TransportCommand::Play);
    let mut live: Vec<Vec<f32>> = vec![Vec::new(), Vec::new()];
    while live[0].len() < automated[0].len() {
        let b = dev.pull(256);
        live[0].extend_from_slice(&b.channels[0]);
        live[1].extend_from_slice(&b.channels[1]);
    }
    live.iter_mut().for_each(|c| c.truncate(automated[0].len()));
    assert!(
        live.iter()
            .zip(&automated)
            .all(|(x, y)| x.iter().zip(y).all(|(p, q)| p.to_bits() == q.to_bits())),
        "live equals offline"
    );
    assert_eq!(engine.stats().script_underruns, 0);
}

#[test]
fn ksp_controls_and_persistent_values_survive_a_save_and_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let runs = {
        let s = studio(dir.path(), Project::empty("ksp ui"));
        let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
        let (_, level, shape) = scripted(&a, dir.path());
        logged(&a, "start level 0 shape 5 runs 1");
        run(
            &a,
            "sampler.control_set",
            json!({ "instrument": 0, "control": level, "value": 70 }),
        );
        run(
            &a,
            "sampler.control_set",
            json!({ "instrument": 0, "control": shape, "value": 1 }),
        );
        // item 3 on the restart path: an instrument edit rebuilds the node and remakes the
        // script; the knob and the menu start from their controls' values
        run(
            &a,
            "sampler.zone_set",
            json!({ "instrument": 0, "zones": [0], "set": { "volume_db": -1.0 } }),
        );
        let l = logged(&a, "start level 70 shape 9");
        let runs = l["instances"][0]["persistent"]["runs"].as_i64().unwrap();
        assert!(runs >= 1, "{l}");
        let model = |s: &Studio| {
            s.handle().session.project().unwrap().instruments[&InstrumentId(0)]
                .script
                .clone()
                .unwrap()
        };
        assert!(model(&s).persistent.is_empty(), "not written yet");

        let steps = s.handle().session.history().unwrap().len();
        let out = run(&a, "file.save", json!({}));
        assert_eq!(out["script_persistent"], json!([0]), "{out}");
        assert_eq!(
            s.handle().session.history().unwrap().len(),
            steps,
            "a save adds no undo step"
        );
        assert!(
            model(&s).persistent.is_empty(),
            "the session is as the person left it"
        );
        // the person's own steps still undo cleanly: the zone edit, then the menu move
        for _ in 0..2 {
            let r = s
                .handle()
                .session
                .undo(&Author::Agent("claude".into()), UndoMode::Stop)
                .unwrap()
                .expect("an undo");
            assert!(r.conflicts.is_empty());
        }
        let p = s.handle().session.project().unwrap();
        let c = &p.instruments[&InstrumentId(0)].controls;
        assert_eq!(c[&ControlId(shape as u32)].value, 0.0);
        assert_eq!(c[&ControlId(level as u32)].value, 70.0);
        runs
    };

    // reopen what was saved
    let saved = ph_formats::load_project(dir.path()).unwrap();
    let inst = &saved.instruments[&InstrumentId(0)];
    assert_eq!(
        inst.script.as_ref().unwrap().persistent["runs"],
        json!(runs),
        "written by the save"
    );
    let level = inst.control_named("Level").unwrap();
    assert_eq!(
        (level.kind, level.min, level.max, level.value),
        (ControlKind::Knob, 0.0, 100.0, 70.0)
    );
    let shape = inst.control_named("Shape").unwrap();
    assert_eq!(
        (shape.kind, shape.display.labels.clone(), shape.value),
        (
            ControlKind::Menu,
            vec!["Soft".to_string(), "Hard".into()],
            1.0
        )
    );
    let s = studio(dir.path(), saved);
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    // the script's own value came back (and counted this instance)
    logged(&a, &format!("start level 70 shape 9 runs {}", runs + 1));
    // re-applying the same script keeps every control as it is
    let out = run(
        &a,
        "sampler.script_set",
        json!({ "instrument": 0, "source": LEVEL }),
    );
    assert_eq!(out["controls"]["created"], json!([]), "{out}");
    assert_eq!(out["controls"]["updated"], json!([]), "{out}");
}
