//! The Beast Sampler window's script panel and live-latency readout (M3b/T3), offscreen
//! through real egui frames: the language and file, the error on its line, the live log, the
//! script-underrun count, and "+X ms live, scripted" next to the instrument. No window is
//! shown and no audio or MIDI device is opened.

mod common;

use common::*;
use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ph_commands::{Caller, Request};
use ph_core::{ChannelId, Project};
use ph_ui::PhApp;
use ph_ui::workspace::WindowId;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

type H = Harness<'static, PhApp>;

fn exec(app: &PhApp, command: &str, params: Value) -> Value {
    app.core
        .studio
        .session
        .execute(&Caller::human(), Request::new(command, params))
        .unwrap_or_else(|e| panic!("{command}: {e}"))
        .result
}

/// A one-zone Beast Sampler channel with `script`, its window open on the Script tab.
fn start(script: &str) -> (H, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("samples")).unwrap();
    let tone: Vec<f32> = (0..4000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    ph_formats::encode::write_wav(
        &dir.path().join("samples/a.wav"),
        &[tone],
        48_000,
        ph_formats::encode::WavFormat::Float32,
    )
    .unwrap();
    let st = studio(dir.path(), Project::empty("Script test"));
    let ctx = egui::Context::default();
    let mut app = PhApp::new(
        &ctx,
        st,
        ph_ui::AppPaths {
            project_dir: dir.path().to_path_buf(),
            assets_dir: assets_dir(),
            library_roots: vec![],
            config_dir: None,
        },
        ph_ui::Hooks::default(),
        ph_engine::EngineConfig::default(),
        None,
    )
    .expect("app starts");
    let made = exec(
        &app,
        "sampler.new",
        json!({ "name": "Scripted", "group": "G" }),
    );
    let inst = made["instrument"].as_u64().unwrap();
    let ch = ChannelId(made["channel"].as_u64().unwrap() as u32);
    exec(
        &app,
        "sampler.zone_add",
        json!({ "instrument": inst, "zones": [
            { "group": made["group"], "sample": "samples/a.wav", "root_key": 60 } ] }),
    );
    exec(
        &app,
        "sampler.script_set",
        json!({ "instrument": inst, "source": script }),
    );
    pump_until(&mut app, 5000, |a| {
        a.core
            .project
            .instruments
            .values()
            .any(|i| i.script.is_some())
    });
    let mut h = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 30.0)
        .build_ui_state(|ui, app: &mut PhApp| app.draw(ui), app);
    {
        let ws = &mut h.state_mut().ws;
        for id in ws.ids().collect::<Vec<_>>() {
            if id != WindowId::Playlist {
                ws.hide(id);
            }
        }
    }
    h.state_mut()
        .core
        .window_requests
        .push((WindowId::Instrument(ch), ph_ui::core::PanelAction::Open));
    frames(&mut h, 6);
    h.get_by_label("Script").click();
    frames(&mut h, 3);
    (h, dir)
}

fn frames(h: &mut H, n: usize) {
    for _ in 0..n {
        h.step();
        std::thread::sleep(Duration::from_millis(6));
    }
}

/// Steps frames until `label` (a substring) is on screen.
fn wait_label(h: &mut H, label: &str) {
    let t = Instant::now();
    while h.query_all_by_label_contains(label).count() == 0 {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "never showed {label:?}: {:?}",
            h.state().core.link.snapshot().scripts
        );
        frames(h, 2);
    }
}

#[test]
fn the_script_panel_shows_the_script_its_log_and_the_latency() {
    let (mut h, _dir) = start("function on_init()\n  log('ready', 42)\nend\n");
    wait_label(&mut h, "Script running");
    // language, file, the source with line numbers, the log line from on_init
    assert!(h.query_all_by_label("Luau").count() >= 1);
    assert!(h.query_all_by_label_contains("scripts/main.luau").count() >= 1);
    assert!(h.query_all_by_label("line 2").count() == 1);
    wait_label(&mut h, "info line 2: ready 42");
    assert!(h.query_all_by_label("Script underruns: 0").count() == 1);
    // the readout: in the header and in the panel
    let readout = h.query_all_by_label_contains("ms live, scripted").count();
    assert!(readout >= 2, "{readout}");
    let sr = h.state().core.link.snapshot().stats.sample_rate;
    let frames_late = h.state().core.link.snapshot().script_latency_frames;
    assert!(frames_late > 0);
    let text = ph_ui::sampler_script::latency_text(frames_late, sr);
    assert!(h.query_all_by_label(&text).count() >= 1, "{text}");
}

#[test]
fn a_script_error_is_shown_on_its_line_and_the_script_is_stopped() {
    let (mut h, _dir) = start("function on_init()\n  log('before')\n  error('boom')\nend\n");
    wait_label(&mut h, "Script stopped");
    wait_label(&mut h, "line 3: error: init callback: boom");
    wait_label(&mut h, "the instrument plays unscripted");
    assert!(
        h.query_all_by_label("line 2").count() == 1,
        "line 2 has no error"
    );
    wait_label(&mut h, "info line 2: before");
    assert!(
        h.query_all_by_label_contains("ms live, scripted").count() >= 1,
        "a script that stopped still declared the latency"
    );
}

#[test]
fn an_instrument_without_a_script_says_so() {
    let (mut h, _dir) = start("function on_init() end");
    let inst = h
        .state()
        .core
        .project
        .instruments
        .keys()
        .next()
        .copied()
        .unwrap();
    exec(
        h.state(),
        "sampler.script_set",
        json!({ "instrument": inst, "remove": true }),
    );
    wait_label(&mut h, "This instrument has no script.");
    assert_eq!(
        h.query_all_by_label_contains("ms live, scripted").count(),
        0
    );
}
