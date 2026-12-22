//! M3b acceptance criterion 1, the Luau half, in full (M3b/T6), through MCP tools alone. An
//! agent loads a generated native instrument whose Luau script does legato (with glide),
//! humanize and a generated harmony note (a diatonic third), changes one line with
//! `sampler.script_set`, reads `sampler.script_log` (its errors come with their lines), writes
//! a 16-bar part and exports it. The export equals the offline oracle bit for bit (and the
//! real-time engine on a simulated device), and `analyze` hears the third the script adds.
//! The controls half is `controls_agent_tests::an_agent_reads_sets_and_automates_imported_controls`.
//!
//! No wall-clock sleeps decide anything: `sampler.script_log` waits for the engine to make
//! the new instance, and the one poll left (the init log line) waits on that line.

use super::*;
use crate::test_util::committed;
use ph_commands::{Grant, Scope};
use ph_sampler_formats::build::examples::{Example, write_example};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn studio(dir: &Path) -> Studio {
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
        Project::empty("scripts"),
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

/// Reads `sampler.script_log` until `done` holds (the script thread logs `on_init` a moment
/// after it makes the instance), for at most 20 s.
fn log_until(a: &Agent, inst: &Value, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        let l = run(a, "sampler.script_log", json!({ "instrument": inst }));
        if done(&l) {
            return l;
        }
        assert!(t.elapsed() < Duration::from_secs(20), "{what}: {l}");
        std::thread::yield_now();
    }
}

fn assets(dir: &Path) -> ph_engine::assets::FileResolver {
    ph_engine::assets::FileResolver::new()
        .with_project_dir(dir)
        .with_assets_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"))
}

fn offline(p: &Project, dir: &Path, block_frames: usize) -> Vec<Vec<f32>> {
    offline_at(p, dir, block_frames, ph_node::Quality::High)
}

fn offline_at(
    p: &Project,
    dir: &Path,
    block_frames: usize,
    quality: ph_node::Quality,
) -> Vec<Vec<f32>> {
    ph_engine::render_offline_with(
        p,
        &ph_engine::RenderSettings {
            mode: ph_engine::PlayMode::Song,
            range: None,
            sample_rate: 48_000,
            quality,
            include_tail: false,
            block_frames,
        },
        &assets(dir),
        None,
    )
    .unwrap()
    .channels
}

fn same_bits(a: &[Vec<f32>], b: &[Vec<f32>]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.to_bits() == q.to_bits())
        })
}

/// The chord `analyze` hears in each bar of the render (`chords.from_audio.by_bar`, "bar.beat
/// symbol"): the first chord of every bar.
fn chords(a: &Agent) -> Vec<String> {
    let v = call(a, "analyze", json!({ "what": ["chords"] }));
    let by_bar = v["chords"]["from_audio"]["by_bar"]
        .as_array()
        .unwrap_or_else(|| panic!("{v}"));
    let mut out: Vec<String> = Vec::new();
    let mut last_bar = 0;
    for entry in by_bar {
        let text = entry.as_str().unwrap();
        let (at, symbol) = text.split_once(' ').unwrap();
        let bar: u32 = at.split('.').next().unwrap().parse().unwrap();
        if bar != last_bar {
            out.push(symbol.to_string());
            last_bar = bar;
        }
    }
    out
}

#[test]
fn an_agent_scripts_legato_humanize_and_harmony_and_the_export_matches_the_oracle() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let folder = write_example(Example::LegatoHarmony, &dir.path().join("lib")).unwrap();
    call(&a, "set_tempo", json!({ "bpm": 120.0 }));
    let loaded = run(
        &a,
        "sampler.load",
        json!({ "path": folder.to_string_lossy() }),
    );
    let (inst, ch) = (loaded["instrument"].clone(), loaded["channel"].clone());
    let l = log_until(&a, &inst, "the script runs", |l| {
        l.to_string().contains("glide 80 ms")
    });
    assert_eq!(l["instances"][0]["running"], true, "{l}");
    assert_eq!(l["errors"], json!([]), "{l}");

    // a mistake first: the error comes back with its line
    let src = Example::LegatoHarmony.script();
    let line = |needle: &str| 1 + src.lines().position(|l| l.contains(needle)).unwrap() as u64;
    let broken = src.replace("local STEPS = 8", "local STEPS = = 8");
    run(
        &a,
        "sampler.script_set",
        json!({ "instrument": inst, "source": broken }),
    );
    let l = log_until(&a, &inst, "the syntax error", |l| {
        !l["errors"].as_array().unwrap().is_empty()
    });
    assert_eq!(l["errors"][0]["line"], line("local STEPS"), "{l}");
    assert_eq!(l["instances"][0]["running"], false, "{l}");

    // one line changed: a faster glide
    let edited = src.replace("local GLIDE = 80 -- ms", "local GLIDE = 40 -- ms");
    assert_ne!(edited, src);
    run(
        &a,
        "sampler.script_set",
        json!({ "instrument": inst, "source": edited }),
    );
    let l = log_until(&a, &inst, "the edited script runs", |l| {
        l.to_string().contains("glide 40 ms")
    });
    assert_eq!(l["instances"][0]["running"], true, "{l}");
    assert_eq!(l["errors"], json!([]), "{l}");
    let info = &l["instances"][0]["lines"][0];
    assert_eq!(info["line"], line("log(\"legato harmony"), "{l}");

    // a 16-bar part in C: two notes a bar, each held a 16th into the next (legato), on the
    // roots of I, IV, V and I. (The chord analysis reads a bare minor third as the major chord
    // a third below it, so the line stays on the major chords.)
    let pat = call(&a, "add_pattern", json!({ "name": "Line" }))["results"][0]["result"]["pattern"]
        .clone();
    let roots = [60u64, 65, 67, 60];
    let notes: Vec<Value> = (0..32u64)
        .map(|i| {
            let root = roots[(i / 2 % 4) as usize];
            let key = if i % 2 == 0 { root } else { root - 12 };
            json!({ "key": key, "start": i * 1920, "length": 1920 + 240, "velocity": 0.75 })
        })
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
    run(
        &a,
        "file.export_audio",
        json!({ "path": "samples/harmony.wav", "bit_depth": 32, "include_tail": false }),
    );
    let exported = ph_formats::decode::decode_file(&dir.path().join("samples/harmony.wav"))
        .unwrap()
        .channels;
    assert!(exported[0].len() >= 16 * 2 * 48_000, "16 bars at 120 BPM");

    // the oracle: the same project rendered offline here, at another block size
    let project = committed(&s);
    let oracle = offline(&project, dir.path(), 64);
    assert!(
        same_bits(&exported, &oracle),
        "the export equals the offline oracle bit for bit"
    );
    // and played in real time on a simulated device (live quality), it equals the offline
    // render at that quality
    let live_oracle = offline_at(&project, dir.path(), 512, ph_node::Quality::Live);
    let (engine, mut dev) = ph_engine::Engine::start_simulated(
        EngineConfig {
            sample_rate: 48_000,
            buffer_frames: 256,
            ..EngineConfig::default()
        },
        Arc::new(assets(dir.path())),
    )
    .unwrap();
    engine.set_project(project.clone()).unwrap();
    engine.transport(ph_engine::TransportCommand::Play);
    let mut live: Vec<Vec<f32>> = vec![Vec::new(), Vec::new()];
    while live[0].len() < live_oracle[0].len() {
        let b = dev.pull(256);
        live[0].extend_from_slice(&b.channels[0]);
        live[1].extend_from_slice(&b.channels[1]);
    }
    live.iter_mut()
        .for_each(|c| c.truncate(live_oracle[0].len()));
    assert!(same_bits(&live, &live_oracle), "live equals offline");
    assert_eq!(engine.stats().script_underruns, 0);
    drop(engine);

    // humanize draws from the seeded stream: another render is the same
    assert!(same_bits(&offline(&project, dir.path(), 256), &oracle));

    // what analyze hears: with the script, a major third over every root (C, F, G, C); without
    // it, the bare roots
    let scripted = chords(&a);
    run(
        &a,
        "sampler.script_set",
        json!({ "instrument": inst, "remove": true }),
    );
    let plain = chords(&a);
    eprintln!("scripted {scripted:?}\nplain {plain:?}");
    let expect = ["C", "F", "G", "C"];
    for (bar, chord) in scripted.iter().enumerate().take(16) {
        assert_eq!(chord, expect[bar % 4], "bar {}: {scripted:?}", bar + 1);
    }
    assert!(
        plain.iter().take(16).all(|c| !expect.contains(&c.as_str())),
        "without the script no bar has its third: {plain:?}"
    );
}

/// M3b criterion 8 through MCP: every M3b command is listed by `list_commands` and describes
/// itself (a summary, every parameter described, unknown parameters refused), and the server
/// instructions tell agents about controls and scripts.
#[test]
fn every_m3b_command_is_listed_and_described_and_the_instructions_name_them() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let listed = call(&a, "list_commands", json!({ "filter": "sampler" }));
    let ids: Vec<&str> = listed["commands"]
        .as_array()
        .unwrap_or_else(|| panic!("{listed}"))
        .iter()
        .map(|c| c.as_str().unwrap().split(' ').next().unwrap())
        .collect();
    for id in crate::coverage::M3B_COMMANDS {
        assert!(ids.contains(id), "{id} is listed: {ids:?}");
        let d = call(&a, "describe_command", json!({ "id": id }));
        assert!(d["summary"].as_str().unwrap().len() > 20, "{id}: {d}");
        assert_eq!(d["params"]["additionalProperties"], json!(false), "{id}");
        let props = d["params"]["properties"].as_object().unwrap();
        assert!(props.contains_key("instrument"), "{id}");
        for (name, p) in props {
            assert!(p["description"].is_string(), "{id}.{name}");
        }
    }
    let text = include_str!("mcp.rs");
    let at = text.find("const INSTRUCTIONS").unwrap();
    let block = &text[at..text[at..].find("pub struct PatternhausServer").unwrap() + at];
    for word in [
        "view controls",
        "sampler.control_set",
        "sampler.script_set",
        "sampler.script_log",
        "sampler.script_persist",
        "on ui_control",
        "file.save writes",
        "luau-api.md",
        "sampler.skin_set",
        "snapshot kind skin",
    ] {
        assert!(block.contains(word), "the instructions mention {word}");
    }
}
