//! Instrument skins in the instrument window (M3b/T4), offscreen through real egui events.
//! No window is shown and no audio or MIDI device is opened.
//!
//! - **Reference images.** The generated native skin and the generated DecentSampler `<ui>`
//!   are rendered by `skin_ui::picture` (the window's drawing operations, rasterised on the
//!   CPU with integer arithmetic) in Neon Slate and Red Line, and compared **exactly** with
//!   `tests/skins/*.png`. Exact is safe because nothing in that path depends on the platform:
//!   no GPU, no libm, no font hinting (see `ph_analysis::skin`). `PH_BLESS=1` rewrites the
//!   references (code-generated, listed in `tests/skins/PROVENANCE.toml`).
//! - **Interaction.** Dragging a skinned knob is one undoable `sampler.control_set` for the
//!   person; a skinned menu picks; a missing image falls back to the app's own widget; an
//!   instrument without a skin shows the generic panel; "Show generic panel" reaches it from a
//!   skin.
//!
//! With `PH_SCREENSHOTS=1` and a GPU adapter, the window is also saved in each theme to
//! `local/reports/m3b-skins/` (git-ignored).

mod common;

use common::*;
use egui::{Event, Modifiers, PointerButton, Pos2, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use ph_analysis::skin::ImageKey;
use ph_commands::{Caller, Request};
use ph_core::{BuiltinImage, ChannelId, ControlId, InstrumentId, Project};
use ph_ui::PhApp;
use ph_ui::workspace::WindowId;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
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

#[derive(Clone, Copy, PartialEq)]
enum Fixture {
    /// The generated native skin (`build::skins::write_native_skin`), loaded.
    Native,
    /// The same, with `ui/knob.png` deleted before loading.
    NativeMissingKnob,
    /// The generated DecentSampler `<ui>` (`build::skins::write_ds_skin`), imported.
    DecentSampler,
    /// A new instrument with controls and no skin.
    Plain,
}

fn start(fx: Fixture, gpu: bool) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let st = studio_with(
        dir.path(),
        Project::empty("Skins test"),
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
    let lib = dir.path().join("library");
    let made = match fx {
        Fixture::Native | Fixture::NativeMissingKnob => {
            let folder = ph_sampler_formats::build::skins::write_native_skin(&lib).unwrap();
            if fx == Fixture::NativeMissingKnob {
                std::fs::remove_file(folder.join("ui/knob.png")).unwrap();
            }
            exec(
                &app,
                "sampler.load",
                json!({ "path": folder.to_string_lossy() }),
            )
        }
        Fixture::DecentSampler => {
            let preset = ph_sampler_formats::build::skins::write_ds_skin(&lib).unwrap();
            exec(
                &app,
                "sampler.import",
                json!({ "path": preset.to_string_lossy() }),
            )
        }
        Fixture::Plain => {
            let m = exec(
                &app,
                "sampler.new",
                json!({ "name": "Plain", "group": "Main" }),
            );
            let i = m["instrument"].clone();
            exec(
                &app,
                "sampler.control_add",
                json!({ "instrument": i, "name": "Cutoff", "kind": "knob" }),
            );
            m
        }
    };
    let inst = InstrumentId(made["instrument"].as_u64().unwrap() as u32);
    let ch = ChannelId(made["channel"].as_u64().unwrap() as u32);
    exec(&app, "pattern.add", json!({}));
    let mut app = app;
    pump_until(&mut app, 5000, |a| {
        a.core.project.instruments.contains_key(&inst)
    });
    let b = Harness::builder()
        .with_size(Vec2::new(1200.0, 900.0))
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
    if fx == Fixture::Plain {
        r.h.get_by_label("Instrument").click();
        r.frames(4);
    }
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

    fn value(&self, name: &str) -> f32 {
        self.h.state().core.project.instruments[&self.inst]
            .control_named(name)
            .unwrap()
            .value
    }

    fn button(&mut self, p: Pos2, pressed: bool) {
        self.h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        self.h.step();
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.h.event(Event::PointerMoved(from));
        self.h.step();
        self.button(from, true);
        for i in 1..=6 {
            let p = from + (to - from) * (i as f32 / 6.0);
            self.h.event(Event::PointerMoved(p));
            self.h.step();
        }
        self.button(to, false);
        self.settle();
    }

    fn click(&mut self, p: Pos2) {
        self.h.event(Event::PointerMoved(p));
        self.h.step();
        self.button(p, true);
        self.button(p, false);
        self.frames(3);
    }

    fn picture(&mut self, theme: &str) -> ph_analysis::skin::Image {
        self.app().set_theme(theme);
        self.frames(2);
        let app = self.h.state();
        let inst = &app.core.project.instruments[&self.inst];
        ph_ui::skin_ui::picture(&app.core, inst, &app.core.theme, 482).expect("a skin")
    }
}

fn reference_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/skins")
}

/// Compares `img` with the reference `name`.png exactly (`PH_BLESS=1` writes it). On a
/// difference the picture is written to `local/reports/m3b-skins/` for a look.
fn check_reference(name: &str, img: &ph_analysis::skin::Image) {
    let path = reference_dir().join(format!("{name}.png"));
    if std::env::var_os("PH_BLESS").is_some_and(|v| v == "1") {
        std::fs::create_dir_all(reference_dir()).unwrap();
        std::fs::write(&path, img.png()).unwrap();
        return;
    }
    let want = ph_analysis::skin::decode_png(
        &std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{}: {e} (PH_BLESS=1 writes it)", path.display())),
    )
    .unwrap();
    if want != *img {
        let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/reports/m3b-skins");
        let _ = std::fs::create_dir_all(&out);
        let _ = std::fs::write(out.join(format!("{name}.actual.png")), img.png());
        let differ = if want.width == img.width && want.height == img.height {
            want.rgba
                .chunks(4)
                .zip(img.rgba.chunks(4))
                .filter(|(a, b)| a != b)
                .count()
        } else {
            usize::MAX
        };
        panic!(
            "{name}: {differ} pixels differ from the reference; see {}",
            out.display()
        );
    }
}

fn pixel(img: &ph_analysis::skin::Image, x: u32, y: u32) -> [u8; 4] {
    let k = ((y * img.width + x) * 4) as usize;
    [
        img.rgba[k],
        img.rgba[k + 1],
        img.rgba[k + 2],
        img.rgba[k + 3],
    ]
}

/// The panel's pixels (everything inside the border under the title bar).
fn panel(img: &ph_analysis::skin::Image) -> Vec<[u8; 4]> {
    let top = ph_analysis::skin::TITLE_H + 2;
    (top..img.height - 2)
        .flat_map(|y| (2..img.width - 2).map(move |x| (x, y)))
        .map(|(x, y)| pixel(img, x, y))
        .collect()
}

#[test]
fn skins_render_to_their_reference_images_in_both_themes() {
    for (fx, name) in [
        (Fixture::Native, "native"),
        (Fixture::DecentSampler, "dspreset"),
    ] {
        let mut r = start(fx, false);
        let slate = r.picture("neon-slate");
        let red = r.picture("red-line");
        check_reference(&format!("{name}-neon-slate"), &slate);
        check_reference(&format!("{name}-red-line"), &red);
        assert_ne!(
            pixel(&slate, 3, 3),
            pixel(&red, 3, 3),
            "{name}: the chrome follows the theme"
        );
        assert!(
            panel(&slate) == panel(&red),
            "{name}: the skin ignores the theme"
        );
    }
}

#[test]
fn the_keyboard_colours_keyswitches_the_range_and_the_active_articulation() {
    use ph_analysis::skin::{KeyInfo, Op, scene};
    let mut r = start(Fixture::Native, false);
    r.frames(2);
    let app = r.h.state();
    let inst = &app.core.project.instruments[&r.inst];
    let keys = ph_control::skin_view::key_info(&app.core.project, inst, None);
    assert_eq!(
        keys,
        KeyInfo {
            range: Some([48, 72]),
            keyswitches: vec![(24, 0xff7a59), (25, 0xffd166)],
            active: Some(24),
        }
    );
    let skin = inst.skin.as_ref().unwrap();
    let sizes = |_: &ph_analysis::skin::ImageKey| Some((64u32, 64u32));
    let ops = scene(skin, &[], &sizes, &keys);
    let fills: Vec<u32> = ops
        .iter()
        .filter_map(|o| match o {
            Op::Fill { color, .. } => Some(color.0 & 0xff_ffff),
            _ => None,
        })
        .collect();
    assert!(
        fills.contains(&0xff7a59) && fills.contains(&0xffd166),
        "keyswitch keys coloured"
    );
    assert!(
        ops.iter()
            .any(|o| matches!(o, Op::Frame { color, .. } if color.0 & 0xff_ffff == 0xffcc33)),
        "the active articulation is framed"
    );
    // switching articulation from the window's keyboard strip moves the frame
    let keys =
        ph_control::skin_view::key_info(&app.core.project, inst, Some(ph_core::ArticulationId(1)));
    assert_eq!(keys.active, Some(25));
}

#[test]
fn dragging_a_skinned_knob_is_one_undoable_step_for_the_person() {
    let mut r = start(Fixture::Native, false);
    assert!(
        r.h.query_by_label("Show generic panel").is_some(),
        "the escape hatch"
    );
    let before = r.h.state().core.studio.session.history().unwrap().len();
    let at = r.h.get_by_label("Cutoff").rect().center();
    r.drag(at, at + Vec2::new(0.0, 50.0));
    let v = r.value("Cutoff");
    assert!(v < 0.75, "the knob moved down: {v}");
    let hist = r.h.state().core.studio.session.history().unwrap();
    assert_eq!(hist.len(), before + 1, "one undo step");
    let last = hist.last().unwrap();
    assert_eq!(last.author, ph_commands::Author::Human);
    assert_eq!(last.commands[0].command, "sampler.control_set");
    r.app().core.send(ph_ui::mapping::undo_mine());
    r.settle();
    assert_eq!(r.value("Cutoff"), 0.75, "undo puts it back");
}

#[test]
fn a_skinned_menu_picks_and_a_switch_toggles() {
    let mut r = start(Fixture::Native, false);
    let at = r.h.get_by_label("Mode: Mid").rect().center();
    r.click(at);
    let at = r.h.get_by_label("Hard").rect().center();
    r.click(at);
    r.settle();
    assert_eq!(r.value("Mode"), 2.0);
    assert!(r.h.query_by_label("Mode: Hard").is_some());
    let at = r.h.get_by_label("Hold").rect().center();
    r.click(at);
    r.settle();
    assert_eq!(r.value("Hold"), 0.0, "the switch toggled off");
    // the same right-click menu as the generic panel's
    let at = r.h.get_by_label("Cutoff").rect().center();
    r.h.event(Event::PointerMoved(at));
    r.h.step();
    for pressed in [true, false] {
        r.h.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        r.h.step();
    }
    r.frames(3);
    assert!(r.h.query_by_label("Create automation clip").is_some());
    assert!(r.h.query_by_label("Show controller lane").is_some());
}

#[test]
fn a_missing_image_falls_back_to_the_apps_own_widget() {
    let mut r = start(Fixture::NativeMissingKnob, false);
    r.frames(2);
    assert!(
        r.h.query_by_label("Cutoff").is_some(),
        "the knob is still there"
    );
    assert!(
        r.h.query_by_label_contains("1 skin warning").is_some()
            || r.h.query_by_label_contains("1 SKIN WARNING").is_some(),
        "the warning is shown"
    );
    let warnings = r.h.state().core.skins[&r.inst].warnings.clone();
    assert!(warnings[0].contains("ui/knob.png"), "{warnings:?}");
    // the picture draws the fallback where the strip was, and still works
    let img = r.picture("neon-slate");
    assert!(panel(&img).iter().any(|p| p[3] == 255));
    let at = r.h.get_by_label("Cutoff").rect().center();
    r.drag(at, at + Vec2::new(0.0, -40.0));
    assert!(
        r.value("Cutoff") > 0.75,
        "the fallback knob drives the control"
    );
}

#[test]
fn an_instrument_without_a_skin_shows_the_generic_panel_and_the_toggle_reaches_it() {
    let r = start(Fixture::Plain, false);
    assert!(
        r.h.query_by_label("Show generic panel").is_none(),
        "no skin, no toggle"
    );
    assert!(
        r.h.query_by_label("Cutoff").is_some(),
        "the generic panel's knob"
    );
    assert!(
        r.h.query_by_label_contains("CONTROLS").is_some()
            || r.h.query_by_label_contains("Controls").is_some()
    );
    let mut r = start(Fixture::Native, false);
    assert!(r.h.query_by_label("Air").is_some());
    r.h.get_by_label("Show generic panel").click();
    r.frames(4);
    let ch = r.ch;
    let inst = r.inst;
    assert!(r.app().core.sampler[&inst].generic, "the toggle is on");
    assert!(
        r.h.query_by_label_contains("CONTROLS").is_some()
            || r.h.query_by_label_contains("Controls").is_some(),
        "generic panel for {ch:?}"
    );
}

#[test]
fn the_window_chrome_colours_match_the_snapshots() {
    for (id, c) in ph_control::skin_view::CHROMES.iter() {
        let t = ph_ui::theme::load_from(id, None).unwrap_or_else(|e| panic!("theme {id}: {e}"));
        assert_eq!(ph_ui::skin_ui::chrome(&t), *c, "{id}");
    }
}

#[test]
fn skins_snapshots() {
    if std::env::var_os("PH_SCREENSHOTS").is_none_or(|v| v != "1") {
        return;
    }
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../local/reports/m3b-skins");
    std::fs::create_dir_all(&dir).unwrap();
    for (fx, name) in [
        (Fixture::Native, "native"),
        (Fixture::DecentSampler, "dspreset"),
    ] {
        for theme in ["neon-slate", "red-line"] {
            let mut r = start(fx, true);
            r.app().set_theme(theme);
            r.frames(6);
            match render!(r.h) {
                Ok(img) => img
                    .save(dir.join(format!("window-{name}-{theme}.png")))
                    .unwrap(),
                Err(e) => eprintln!("no picture: {e}"),
            }
            let p = r.picture(theme);
            std::fs::write(dir.join(format!("picture-{name}-{theme}.png")), p.png()).unwrap();
        }
    }
    let _ = (ControlId(0), Path::new(""));
}

/// The window's textures belong to the context that paints them, and a skin that gains a
/// built-in image loads it (the cache is keyed on the images, not only the files).
#[test]
fn skin_textures_load_into_the_painting_context_and_follow_the_skin() {
    let mut r = start(Fixture::Native, false);
    r.frames(2);
    let ids = r.h.state().core.skins[&r.inst].texture_ids();
    let names: Vec<ImageKey> = ids.iter().map(|(k, _)| k.clone()).collect();
    for f in ["ui/bg.png", "ui/knob.png", "ui/off.png", "ui/on.png"] {
        assert!(
            names.contains(&ImageKey::File(f.into())),
            "{f} in {names:?}"
        );
    }
    assert!(names.contains(&ImageKey::Builtin(BuiltinImage::Slider)));
    {
        let tex = r.h.ctx.tex_manager();
        let tex = tex.read();
        for (k, id) in &ids {
            assert!(
                tex.meta(*id).is_some(),
                "{k:?} is not in the window's context"
            );
        }
    }

    // an agent adds a widget with another built-in image: it loads
    let inst = r.inst;
    let mut skin = r.h.state().core.project.instruments[&inst]
        .skin
        .clone()
        .unwrap();
    skin.widgets.push(
        ph_core::SkinWidget::new(ph_core::WidgetKind::Knob, 400.0, 100.0, 60.0, 60.0)
            .with_control("Air")
            .with_image(ph_core::SkinImage::builtin(BuiltinImage::Knob)),
    );
    exec(
        r.app(),
        "sampler.skin_set",
        json!({ "instrument": inst.0, "skin": skin }),
    );
    r.settle();
    let names: Vec<ImageKey> = r.h.state().core.skins[&inst]
        .texture_ids()
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert!(
        names.contains(&ImageKey::Builtin(BuiltinImage::Knob)),
        "{names:?}"
    );
}
