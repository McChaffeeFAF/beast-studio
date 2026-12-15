//! M3b/T2: instrument controls through MCP alone (the controls half of M3b acceptance
//! criterion 1). An agent imports a generated DecentSampler instrument whose `<ui>` has
//! knobs bound to parameters, reads them with `get_state { view: controls }`, sets one,
//! automates another over 8 bars and exports; the export equals the offline oracle.

use super::*;
use crate::test_util::committed;
use ph_commands::{Grant, Scope};
use serde_json::{Value, json};
use std::path::Path;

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
        Project::empty("controls"),
    )
    .unwrap()
}

fn call(a: &Agent, tool: &str, args: Value) -> Value {
    let out = a.call("claude", tool, args.clone());
    assert!(!out.is_error, "{tool} {args}: {:?}", out.blocks);
    out.value().unwrap_or(Value::Null)
}

/// A saw-ish tone (rich in harmonics, so the filter is heard), 3 s.
fn tone(path: &Path) {
    let n = 48_000 * 3;
    let x: Vec<f32> = (0..n)
        .map(|i| {
            let p = (i as f32 * 220.0 / 48_000.0).fract();
            0.3 * (2.0 * p - 1.0)
        })
        .collect();
    ph_formats::encode::write_wav(path, &[x], 48_000, ph_formats::encode::WavFormat::Float32)
        .unwrap();
}

/// A generated preset: a Volume knob (instrument `AMP_VOLUME`) and a Tone knob (the
/// instrument low-pass's `FX_FILTER_FREQUENCY`, a table), as Pianobook-style panels have.
fn write_preset(dir: &Path) -> std::path::PathBuf {
    let lib = dir.join("incoming/keys");
    std::fs::create_dir_all(&lib).unwrap();
    tone(&lib.join("c4.wav"));
    let p = lib.join("keys.dspreset");
    std::fs::write(
        &p,
        r#"<DecentSampler minVersion="1.0.0">
  <ui width="400" height="200"><tab name="main">
    <labeled-knob x="10" y="10" label="Volume" minValue="0" maxValue="1" value="0.8"><binding type="amp" level="instrument" position="0" parameter="AMP_VOLUME" translationOutputMin="0" translationOutputMax="1"/></labeled-knob>
    <labeled-knob x="90" y="10" label="Tone" minValue="0" maxValue="1" value="0.2"><binding type="effect" level="instrument" position="0" parameter="FX_FILTER_FREQUENCY" translation="table" translationTable="0,200;0.5,2000;1,16000"/></labeled-knob>
  </tab></ui>
  <groups><group name="Keys"><sample path="c4.wav" rootNote="60" loNote="36" hiNote="84"/></group></groups>
  <effects><effect type="lowpass" frequency="20000"/></effects>
</DecentSampler>"#,
    )
    .unwrap();
    p
}

fn control<'a>(view: &'a Value, name: &str) -> &'a Value {
    view["instruments"][0]["controls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("control {name} in {view}"))
}

fn read_f32_wav(path: &Path) -> Vec<Vec<f32>> {
    ph_formats::decode::decode_file(path).unwrap().channels
}

#[test]
fn an_agent_reads_sets_and_automates_imported_controls() {
    let dir = tempfile::tempdir().unwrap();
    let s = studio(dir.path());
    let a = Agent::new(s.handle(), Grants::fixed(Grant(vec![Scope::Full])));
    let preset = write_preset(dir.path());
    let run = |id: &str, params: Value| call(&a, "run", json!({ "id": id, "params": params }));
    let out = run(
        "sampler.import",
        json!({ "path": preset.to_string_lossy(), "collect": true }),
    );
    let ch = out["results"][0]["result"]["channel"].as_u64().unwrap();

    // read: both knobs, their values, bindings and automation state
    let v = call(&a, "get_state", json!({ "view": "controls" }));
    let (vol, tone) = (control(&v, "Volume"), control(&v, "Tone"));
    assert_eq!(vol["value"], json!(0.8f32), "{v}");
    assert_eq!(vol["bindings"][0]["target"]["kind"], "instrument", "{v}");
    assert_eq!(tone["bindings"][0]["target"]["kind"], "effect", "{v}");
    assert_eq!(tone["bindings"][0]["target"]["param"], "cutoff", "{v}");
    assert_eq!(tone["automated"], false, "{v}");
    let (vid, tid) = (vol["id"].as_u64().unwrap(), tone["id"].as_u64().unwrap());

    // set one
    run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": vid, "value": 0.5 }),
    );
    // a part: one held chord per bar over 8 bars
    run("pattern.add", json!({}));
    let bar = 4 * 960u64;
    let notes: Vec<Value> = (0..8u64)
        .flat_map(|b| {
            [48u8, 55, 60].map(|k| json!({ "key": k, "start": b * bar, "length": bar - 240 }))
        })
        .collect();
    run(
        "note.add",
        json!({ "pattern": 0, "channel": ch, "notes": notes }),
    );
    run(
        "playlist.add_clip",
        json!({ "track": 0, "pattern": 0, "start": 0 }),
    );
    // automate the other over 8 bars: dark to bright
    let param = tone["param"].as_str().unwrap().to_string();
    call(
        &a,
        "add_automation",
        json!({ "target": format!("channel/{ch}/param/{param}"), "start": 0,
                "length": 8 * bar, "track": 1,
                "points": [{ "tick": 0, "value": 0.0 }, { "tick": 8 * bar - 1, "value": 1.0 }] }),
    );
    let v = call(&a, "get_state", json!({ "view": "controls" }));
    assert_eq!(control(&v, "Volume")["value"], json!(0.5f32), "{v}");
    let t = control(&v, "Tone");
    assert_eq!(t["automated"], true, "{v}");
    assert_eq!(t["automation"][0]["channel"], json!(ch), "{v}");
    assert_eq!(t["automation"][0]["points"], 2, "{v}");
    assert_eq!(control(&v, "Volume")["automated"], false, "{v}");
    assert_eq!(tid, t["id"].as_u64().unwrap());

    // render through MCP
    run(
        "file.export_audio",
        json!({ "path": "samples/controls.wav", "bit_depth": 32, "include_tail": false }),
    );
    let exported = read_f32_wav(&dir.path().join("samples/controls.wav"));

    // the oracle: the same project rendered offline here, at another block size
    let project = committed(&s);
    let assets = ph_engine::assets::FileResolver::new()
        .with_project_dir(dir.path())
        .with_assets_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
    let render = |p: &Project| {
        ph_engine::render_offline_with(
            p,
            &ph_engine::RenderSettings {
                mode: ph_engine::PlayMode::Song,
                range: None,
                sample_rate: 48_000,
                quality: ph_node::Quality::High,
                include_tail: false,
                block_frames: 64,
            },
            &assets,
            None,
        )
        .unwrap()
        .channels
    };
    let oracle = render(&project);
    assert_eq!(exported.len(), oracle.len());
    for (e, o) in exported.iter().zip(&oracle) {
        assert_eq!(e.len(), o.len(), "length");
        assert!(
            e.iter().zip(o).all(|(x, y)| x.to_bits() == y.to_bits()),
            "the export equals the offline oracle bit for bit"
        );
    }
    let peak = |x: &[f32]| x.iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!(peak(&exported[0]) > 0.01, "it sounds");
    // the automation is heard: the last bar is brighter (more energy above the dark cutoff)
    // than the first, which the same part without the automation does not show
    let mut plain = (*project).clone();
    let clip = *plain
        .clips
        .iter()
        .find(|(_, c)| c.automation().is_some())
        .unwrap()
        .0;
    std::sync::Arc::make_mut(&mut plain.clips).remove(&clip);
    let flat = render(&plain);
    assert!(
        exported[0]
            .iter()
            .zip(&flat[0])
            .any(|(x, y)| (x - y).abs() > 1e-3),
        "the automated Tone knob moves the sound"
    );
    let rough = |x: &[f32]| x.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f32>();
    let n = exported[0].len();
    let (first, last) = (&exported[0][..n / 8], &exported[0][n - n / 8..]);
    assert!(
        rough(last) > 1.5 * rough(first),
        "brighter at the end: {} vs {}",
        rough(last),
        rough(first)
    );
}
