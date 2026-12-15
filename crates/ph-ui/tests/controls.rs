//! Instrument controls on the sampler's generic panel (M3b/T2), offscreen through real egui
//! events: the controls are drawn (knob, slider, menu, switch, label) in both built-in themes,
//! dragging a knob is one undoable `sampler.control_set` attributed to the person, a menu
//! picks a value, and the right-click menu offers automation and the controller lane. No
//! window is shown and no audio or MIDI device is opened.
//!
//! With `PH_SCREENSHOTS=1` and a GPU adapter, the panel is saved in each theme to
//! `local/reports/m3b-ui/` (git-ignored).

mod common;

use common::*;
use egui::{Event, Modifiers, PointerButton, Pos2, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ph_commands::{Caller, Request};
use ph_core::{ChannelId, Control, ControlId, InstrumentId, Project};
use ph_ui::PhApp;
use ph_ui::workspace::WindowId;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

type H = Harness<'static, PhApp>;

fn exec(app: &PhApp, command: &str, params: Value) -> Value {
    app.core
        .studio
        .session
        .execute(&Caller::human(), Request::new(command, params))
        .unwrap_or_else(|e| panic!("{command}: {e}"))
        .result
}

struct Rig {
    h: H,
    _dir: tempfile::TempDir,
    inst: InstrumentId,
    ch: ChannelId,
}

/// One Beast Sampler channel whose instrument has a knob (bound to the group's cutoff, CC
/// 74), a slider, a three-item menu, a switch and a label; its window is open on the
/// Instrument tab.
fn start(gpu: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let st = studio_with(
        dir.path(),
        Project::empty("Controls test"),
        ph_sampler_formats::Importers::builtin(),
    );
    let ctx = egui::Context::default();
    let app = PhApp::new(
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
        json!({ "name": "Pad", "group": "Main" }),
    );
    let inst = InstrumentId(made["instrument"].as_u64().unwrap() as u32);
    let ch = ChannelId(made["channel"].as_u64().unwrap() as u32);
    for c in [
        json!({ "name": "Cutoff", "kind": "knob", "min": 0, "max": 1, "default": 0.5, "cc": 74,
                "bindings": [{ "target": { "kind": "group", "group": 0, "param": "gain" },
                               "from": 0, "to": 1 }] }),
        json!({ "name": "Air", "kind": "slider", "unit": "percent" }),
        json!({ "name": "Mode", "kind": "menu", "labels": ["Soft", "Mid", "Hard"] }),
        json!({ "name": "Hold", "kind": "switch" }),
        json!({ "name": "About", "kind": "label", "label": "Pad v1" }),
    ] {
        let mut c = c;
        c["instrument"] = json!(inst);
        exec(&app, "sampler.control_add", c);
    }
    exec(&app, "pattern.add", json!({}));
    let mut app = app;
    pump_until(&mut app, 5000, |a| {
        a.core
            .project
            .instruments
            .get(&inst)
            .is_some_and(|i| i.controls.len() == 5)
    });
    let b = Harness::builder()
        .with_size(Vec2::new(1400.0, 1000.0))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 30.0);
    let b = if gpu { b.wgpu() } else { b };
    let mut h = b.build_ui_state(|ui, app: &mut PhApp| app.draw(ui), app);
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
    let mut r = Rig {
        h,
        _dir: dir,
        inst,
        ch,
    };
    r.frames(6);
    r.app().ws.maximize_toggle(WindowId::Instrument(ch));
    r.frames(3);
    r.h.get_by_label("Instrument").click();
    r.frames(4);
    r
}

impl Rig {
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.h.step();
            std::thread::sleep(Duration::from_millis(6));
        }
    }

    fn app(&mut self) -> &mut PhApp {
        self.h.state_mut()
    }

    fn settle(&mut self) {
        for _ in 0..600 {
            self.frames(1);
            if self.h.state().core.dispatch.in_flight() == 0 {
                break;
            }
        }
        if let Ok(target) = self.h.state().core.studio.session.project() {
            for _ in 0..600 {
                let p = &self.h.state().core.project;
                if Arc::ptr_eq(p, &target) || **p == *target {
                    break;
                }
                self.frames(1);
            }
        }
        self.frames(4);
    }

    fn control(&self, id: u32) -> Control {
        self.h.state().core.project.instruments[&self.inst]
            .control(ControlId(id))
            .unwrap()
            .clone()
    }

    fn button(&mut self, p: Pos2, button: PointerButton, pressed: bool) {
        self.h.event(Event::PointerButton {
            pos: p,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        });
        self.h.step();
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.h.event(Event::PointerMoved(from));
        self.h.step();
        self.button(from, PointerButton::Primary, true);
        for i in 1..=6 {
            let p = from + (to - from) * (i as f32 / 6.0);
            self.h.event(Event::PointerMoved(p));
            self.h.step();
        }
        self.button(to, PointerButton::Primary, false);
        self.settle();
    }

    fn click(&mut self, p: Pos2) {
        self.h.event(Event::PointerMoved(p));
        self.h.step();
        self.button(p, PointerButton::Primary, true);
        self.button(p, PointerButton::Primary, false);
        self.frames(3);
    }

    fn right_click(&mut self, p: Pos2) {
        self.h.event(Event::PointerMoved(p));
        self.h.step();
        self.button(p, PointerButton::Secondary, true);
        self.button(p, PointerButton::Secondary, false);
        self.frames(3);
    }
}

#[test]
fn the_panel_draws_every_control_in_both_themes() {
    for theme in ["neon-slate", "red-line"] {
        let mut r = start(false);
        r.app().set_theme(theme);
        r.frames(4);
        for name in ["Cutoff", "Air", "Mode: Soft", "Hold"] {
            assert!(r.h.query_by_label(name).is_some(), "{theme}: {name} drawn");
        }
        assert!(
            r.h.query_by_label_contains("PAD V1").is_some()
                || r.h.query_by_label_contains("Pad v1").is_some(),
            "{theme}: the label"
        );
        // the menu shows its current item
        assert!(
            r.h.query_by_label("Mode: Soft").is_some(),
            "{theme}: the menu's choice"
        );
    }
}

#[test]
fn dragging_a_knob_is_one_undoable_step_for_the_person() {
    let mut r = start(false);
    let before = r.h.state().core.studio.session.history().unwrap().len();
    let at = r.h.get_by_label("Cutoff").rect().center();
    r.drag(at, at + Vec2::new(0.0, -60.0));
    let c = r.control(0);
    assert!(c.value > 0.5, "the knob moved up: {}", c.value);
    let hist = r.h.state().core.studio.session.history().unwrap();
    assert_eq!(hist.len(), before + 1, "one undo step");
    let last = hist.last().unwrap();
    assert_eq!(
        last.author,
        ph_commands::Author::Human,
        "attributed to the person"
    );
    assert_eq!(last.commands[0].command, "sampler.control_set");
    r.app().core.send(ph_ui::mapping::undo_mine());
    r.settle();
    assert_eq!(r.control(0).value, 0.5, "undo puts it back");
}

#[test]
fn a_menu_picks_a_value_and_the_switch_toggles() {
    let mut r = start(false);
    let at = r.h.get_by_label("Mode: Soft").rect().center();
    r.click(at);
    let at = r.h.get_by_label("Hard").rect().center();
    r.click(at);
    r.settle();
    assert_eq!(r.control(2).value, 2.0);
    assert!(r.h.query_by_label("Mode: Hard").is_some());
    r.h.get_by_label("Hold").click();
    r.frames(2);
    r.settle();
    assert_eq!(r.control(3).value, 1.0);
}

#[test]
fn right_click_offers_automation_and_the_controller_lane() {
    let mut r = start(false);
    let at = r.h.get_by_label("Cutoff").rect().center();
    r.right_click(at);
    assert!(r.h.query_by_label("Create automation clip").is_some());
    r.h.get_by_label("Show CC 74 lane").click();
    r.frames(4);
    let ch = r.ch;
    let app = r.app();
    assert!(
        app.ws.is_visible(WindowId::PianoRoll),
        "the piano roll opens"
    );
    assert_eq!(app.core.roll.channel, Some(ch));
    assert_eq!(
        app.core.roll.lane.kind,
        ph_ui::piano_roll::lanes::LaneKind::Controller(ph_core::Controller::Cc(74))
    );
    // a control without a learned CC has the lane entry greyed out; automation still works
    let at = r.h.get_by_label("Mode: Soft").rect().center();
    r.right_click(at);
    r.h.get_by_label("Create automation clip").click();
    r.frames(3);
    r.settle();
    let target = ph_ui::controls_ui::target(ch, ControlId(2));
    let p = &r.h.state().core.project;
    assert!(
        p.clips
            .values()
            .any(|c| c.automation().is_some_and(|a| a.target == target)),
        "an automation clip for ctl.2: {:?}; toasts {:?}",
        p.clips
            .values()
            .filter_map(|c| c.automation())
            .map(|a| &a.target)
            .collect::<Vec<_>>(),
        r.h.state()
            .core
            .toasts
            .iter()
            .map(|t| &t.text)
            .collect::<Vec<_>>()
    );
}

#[test]
fn controls_panel_snapshots() {
    if std::env::var_os("PH_SCREENSHOTS").is_none_or(|v| v != "1") {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/reports/m3b-ui");
    std::fs::create_dir_all(&dir).unwrap();
    for theme in ["neon-slate", "red-line"] {
        let mut r = start(true);
        r.app().set_theme(theme);
        r.frames(6);
        match render!(r.h) {
            Ok(img) => img.save(dir.join(format!("controls-{theme}.png"))).unwrap(),
            Err(e) => eprintln!("no picture: {e}"),
        }
    }
}
