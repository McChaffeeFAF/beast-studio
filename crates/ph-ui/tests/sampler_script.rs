//! The Beast Sampler window's script panel and live-latency readout (M3b/T3) and its script
//! editor (M3b/T6, acceptance criterion 5), offscreen through real egui frames: the language
//! and file, the error on its line, the live log, the script-underrun count, "+X ms live,
//! scripted" next to the instrument; editing, applying during playback, an error on its line
//! and undoing the apply. No window is shown and no audio or MIDI device is opened.

mod common;

use common::*;
use egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ph_commands::{Author, Caller, Request};
use ph_core::{ChannelId, InstrumentId, Project};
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

fn instrument(h: &H) -> InstrumentId {
    *h.state().core.project.instruments.keys().next().unwrap()
}

fn applied(h: &H) -> String {
    let inst = instrument(h);
    h.state().core.project.instruments[&inst]
        .script
        .as_ref()
        .map(|s| s.source.clone())
        .unwrap_or_default()
}

/// Selects `needle` in the editor's text (its first occurrence) and types `with` over it, as a
/// person would after selecting it.
fn type_over(h: &mut H, needle: &str, with: &str) {
    let inst = instrument(h);
    let text =
        ph_ui::sampler_script::buffer(&h.state().core, &h.state().core.project.instruments[&inst])
            .unwrap()
            .0
            .text;
    let at = text
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} in {text:?}"));
    let (a, b) = (
        text[..at].chars().count(),
        text[..at + needle.len()].chars().count(),
    );
    h.get_by_label("Script editor").click();
    frames(h, 2);
    let id = ph_ui::sampler_script::editor_id(inst);
    let mut st = egui::TextEdit::load_state(&h.ctx, id).expect("the editor has state");
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(a),
        egui::text::CCursor::new(b),
    )));
    st.store(&h.ctx, id);
    h.get_by_label("Script editor").type_text(with);
    frames(h, 2);
}

fn wait_for(h: &mut H, what: &str, mut done: impl FnMut(&H) -> bool) {
    let t = Instant::now();
    while !done(h) {
        assert!(t.elapsed() < Duration::from_secs(20), "timed out: {what}");
        frames(h, 2);
    }
}

/// M3b acceptance criterion 5: open a scripted instrument's editor during playback, edit a
/// line and apply (the new script runs and playback never stops), introduce an error (it
/// shows on its line, its message on hover), and undo the apply (the old script is back).
/// Each apply is one undo step attributed to the person; text editing is the editor's own.
#[test]
fn the_editor_applies_during_playback_shows_errors_on_their_line_and_undoes() {
    let v1 = "function on_init()\n  log('version', 1)\nend\nfunction on_note(e)\nend\n";
    let (mut h, _dir) = start(v1);
    let ch = *h.state().core.project.channels.keys().next().unwrap();
    // play: a pattern of notes on the channel, looped in pattern mode
    let pat = exec(h.state(), "pattern.add", json!({}))["pattern"].clone();
    exec(
        h.state(),
        "note.add",
        json!({ "pattern": pat, "channel": ch, "notes": [
            { "key": 60, "start": 0, "length": 480 }, { "key": 64, "start": 960, "length": 480 } ] }),
    );
    exec(
        h.state(),
        "transport.set_mode",
        json!({ "mode": "pattern", "pattern": pat }),
    );
    exec(h.state(), "transport.play", json!({}));
    wait_label(&mut h, "info line 2: version 1");
    let pos = |h: &H| h.state().core.link.snapshot().status.position;
    let playing = |h: &H| h.state().core.link.snapshot().status.playing;
    wait_for(&mut h, "playback runs", |h| playing(h) && pos(h) > 0);
    let undo_steps = h.state().core.studio.session.history().unwrap().len();

    // edit a line: unapplied, marked, the project untouched
    type_over(&mut h, "1)", "2)");
    assert!(h.query_all_by_label("Unapplied edits").count() == 1);
    assert_eq!(
        applied(&h),
        v1,
        "an edit never changes the project until applied"
    );
    assert_eq!(
        h.state().core.studio.session.history().unwrap().len(),
        undo_steps,
        "typing is not project history"
    );
    // apply with the shortcut, while the editor has focus
    let before = pos(&h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Enter);
    frames(&mut h, 2);
    let v2 = v1.replace("1)", "2)");
    wait_for(&mut h, "the apply lands", |h| applied(h) == v2);
    wait_label(&mut h, "info line 2: version 2");
    assert_eq!(h.query_all_by_label("Unapplied edits").count(), 0);
    assert!(playing(&h), "playback did not stop");
    wait_for(&mut h, "the playhead moves on", |h| pos(h) != before);
    assert!(playing(&h));
    let history = h.state().core.studio.session.history().unwrap();
    assert_eq!(history.len(), undo_steps + 1, "one apply is one undo step");
    let last = history.last().unwrap();
    assert_eq!(last.author, Author::Human);
    assert_eq!(last.commands[0].command, "sampler.script_set");

    // an error: shown on its line, its message on hover
    type_over(&mut h, "log('version', 2)", "error('boom')");
    h.get_by_label("Apply").click();
    frames(&mut h, 2);
    wait_label(&mut h, "line 2: error: init callback: boom");
    wait_label(&mut h, "Script stopped");
    assert!(playing(&h), "an error never stops playback");
    h.get_by_label("line 2: error: init callback: boom").hover();
    frames(&mut h, 30);
    assert!(
        h.query_all_by_label_contains("line 2: init callback: boom")
            .count()
            >= 1,
        "the message shows on hover"
    );
    assert_eq!(
        h.query_all_by_label("line 1").count(),
        1,
        "line 1 has no error"
    );

    // undo the apply (Edit > Undo): the old script is back, running, in the editor too
    h.get_by_label("Edit").click();
    frames(&mut h, 2);
    h.get_by_label("Undo (mine)").click();
    wait_for(&mut h, "the undo lands", |h| applied(h) == v2);
    wait_label(&mut h, "info line 2: version 2");
    wait_label(&mut h, "Script running");
    let inst = instrument(&h);
    let shown =
        ph_ui::sampler_script::buffer(&h.state().core, &h.state().core.project.instruments[&inst])
            .unwrap();
    assert_eq!(shown.0.text, v2, "the editor follows the project");
    assert!(!shown.1);
    assert!(playing(&h));
}

/// A draft lives while the instrument's window is open; closing the window drops it, and
/// Revert drops it at once.
#[test]
fn unapplied_edits_are_kept_per_instrument_until_the_window_closes() {
    let src = "function on_init()\n  log('a')\nend\n";
    let (mut h, _dir) = start(src);
    wait_label(&mut h, "Script running");
    type_over(&mut h, "'a'", "'b'");
    let inst = instrument(&h);
    assert!(h.state().core.script_drafts.contains_key(&inst));
    // other tabs and back: still there
    h.get_by_label("Zone").click();
    frames(&mut h, 3);
    h.get_by_label("Script").click();
    frames(&mut h, 3);
    assert!(h.query_all_by_label("Unapplied edits").count() == 1);
    h.get_by_label("Revert").click();
    frames(&mut h, 3);
    assert_eq!(h.query_all_by_label("Unapplied edits").count(), 0);
    assert!(!h.state().core.script_drafts.contains_key(&inst));
    type_over(&mut h, "'a'", "'c'");
    assert!(h.state().core.script_drafts.contains_key(&inst));
    let ch = *h.state().core.project.channels.keys().next().unwrap();
    h.state_mut().ws.hide(WindowId::Instrument(ch));
    frames(&mut h, 3);
    assert!(
        !h.state().core.script_drafts.contains_key(&inst),
        "closing the window drops the draft"
    );
    assert_eq!(applied(&h), src, "and the project never saw it");
}

/// An instrument without a script offers new Luau and KSP scripts; applying one creates it.
#[test]
fn a_new_script_is_written_in_the_editor_and_applied() {
    let (mut h, _dir) = start("function on_init() end");
    let inst = instrument(&h);
    exec(
        h.state(),
        "sampler.script_set",
        json!({ "instrument": inst, "remove": true }),
    );
    wait_label(&mut h, "This instrument has no script.");
    h.get_by_label("New Luau script").click();
    frames(&mut h, 3);
    assert!(h.query_all_by_label("Unapplied edits").count() == 1);
    type_over(
        &mut h,
        "function on_note(e)",
        "function on_init() log('new') end\nfunction on_note(e)",
    );
    h.get_by_label("Apply").click();
    wait_label(&mut h, "info line 2: new");
    assert!(applied(&h).contains("log('new')"));
}

/// The editor in every built-in theme: drawn, numbered, highlighted with that theme's
/// colours (the layout the editor uses colours its keyword with the theme's keyword colour).
#[test]
fn the_editor_draws_in_every_theme() {
    for theme in ["neon-red", "neon-slate", "red-line"] {
        let (mut h, _dir) = start("function on_init()\n  error('x')\nend\n");
        h.state_mut().set_theme(theme);
        frames(&mut h, 4);
        wait_label(&mut h, "line 2: error: init callback: x");
        assert!(h.query_by_label("Script editor").is_some(), "{theme}");
        assert_eq!(h.query_all_by_label("line 1").count(), 1, "{theme}");
        let t = h.state().core.theme.clone();
        assert_eq!(t.id, theme);
        let job = ph_ui::script_highlight::layout(
            ph_core::ScriptLanguage::Luau,
            "function on_init()\n",
            &t,
            egui::FontId::monospace(12.0),
            &Default::default(),
        );
        let kw = ph_ui::script_highlight::Token::Keyword;
        assert_eq!(job.sections[0].format.color, t.syntax(kw), "{theme}");
    }
}
