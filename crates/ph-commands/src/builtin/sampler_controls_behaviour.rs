//! Behaviour tests for `sampler.control_*` and `sampler.script_*` (M3b/T0).

use crate::*;
use ph_core::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig {
    s: Session,
    h: NullHost,
    who: Caller,
}

impl Rig {
    /// Instrument 0 on channel 0 with group 0 and zone 0.
    fn new() -> Self {
        let mut r = Rig {
            s: Session::new(Arc::new(Registry::with_builtins()), Project::empty("M3b")),
            h: NullHost::default(),
            who: Caller::human(),
        };
        r.run("sampler.new", json!({ "name": "Keys", "group": "Main" }));
        r.run(
            "sampler.zone_add",
            json!({ "instrument": 0, "zones": [
                { "group": 0, "sample": "samples/C4.wav", "root_key": 60 } ] }),
        );
        r
    }

    fn try_run(&mut self, cmd: &str, params: Value) -> CmdResult<Executed> {
        self.s
            .execute(&self.who, Request::new(cmd, params), &mut self.h)
    }

    fn run(&mut self, cmd: &str, params: Value) -> Value {
        match self.try_run(cmd, params) {
            Ok(o) => o.result,
            Err(e) => panic!("{cmd}: {e}"),
        }
    }

    fn err(&mut self, cmd: &str, params: Value) -> String {
        match self.try_run(cmd, params) {
            Ok(o) => panic!("{cmd} should fail, got {:?}", o.result),
            Err(e) => e.to_string(),
        }
    }

    fn inst(&self) -> &HausInstrument {
        self.s.project().instrument(InstrumentId(0)).unwrap()
    }
}

#[test]
fn control_add_set_bind_and_remove_are_undoable_edits() {
    let mut r = Rig::new();
    let out = r.run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "Volume", "kind": "knob", "default": 0.8,
                "unit": "percent", "cc": 7 }),
    );
    assert_eq!(
        out,
        json!({ "instrument": 0, "control": 0, "param": "ctl.0" })
    );
    let c = r.inst().control(ControlId(0)).unwrap().clone();
    assert_eq!(
        (c.min, c.max, c.default, c.value, c.cc),
        (0.0, 1.0, 0.8, 0.8, Some(7))
    );
    let out = r.run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "Mic", "kind": "menu",
                "labels": ["Close", "Room", "Hall"] }),
    );
    assert_eq!(out["control"], 1);
    assert_eq!(r.inst().control(ControlId(1)).unwrap().max, 2.0);
    // names are unique and identifier-like
    assert!(
        r.err(
            "sampler.control_add",
            json!({ "instrument": 0, "name": "Volume", "kind": "knob" })
        )
        .contains("already used")
    );
    assert!(
        r.err(
            "sampler.control_add",
            json!({ "instrument": 0, "name": "2x", "kind": "knob" })
        )
        .contains("control name")
    );

    // move a value: clamped and snapped
    let out = r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": 1, "value": 1.6 }),
    );
    assert_eq!(out, json!({ "control": 1, "value": 2.0 }));
    let out = r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": 0, "value": 3 }),
    );
    assert_eq!(out["value"], 1.0);
    // change the definition; an unknown field is refused
    r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": 0, "set": { "label": "Vol", "max": 0.5 } }),
    );
    let c = r.inst().control(ControlId(0)).unwrap();
    assert_eq!(
        (c.label.as_str(), c.max, c.value, c.default),
        ("Vol", 0.5, 0.5, 0.5)
    );
    assert!(
        r.err(
            "sampler.control_set",
            json!({ "instrument": 0, "control": 0, "set": { "bindings": [] } })
        )
        .contains("no field")
    );

    // bind to the group's gain and a script variable; a missing group is refused
    let out = r.run(
        "sampler.control_bind",
        json!({ "instrument": 0, "control": 0, "add": [
            { "target": { "kind": "group", "group": 0, "param": "gain" }, "from": 0, "to": 1 },
            { "target": { "kind": "script", "variable": "level" }, "from": 0, "to": 127 } ] }),
    );
    assert_eq!(out, json!({ "control": 0, "bindings": 2 }));
    assert!(
        r.err(
            "sampler.control_bind",
            json!({ "instrument": 0, "control": 0, "add": [
            { "target": { "kind": "group", "group": 9, "param": "gain" }, "from": 0, "to": 1 } ] })
        )
        .contains("missing group")
    );
    // group removal takes the binding with it, as one undo step
    let before = r.s.project().clone();
    r.run(
        "sampler.group_remove",
        json!({ "instrument": 0, "group": 0 }),
    );
    assert_eq!(r.inst().control(ControlId(0)).unwrap().bindings.len(), 1);
    r.s.undo(&Author::Human).unwrap().unwrap();
    assert_eq!(r.s.project(), &before);
    r.run(
        "sampler.control_bind",
        json!({ "instrument": 0, "control": 0, "clear": true }),
    );
    assert!(r.inst().control(ControlId(0)).unwrap().bindings.is_empty());

    // remove, then undo brings it back with its id
    r.run(
        "sampler.control_remove",
        json!({ "instrument": 0, "control": 1 }),
    );
    assert!(r.inst().control(ControlId(1)).is_err());
    r.s.undo(&Author::Human).unwrap().unwrap();
    assert_eq!(r.inst().control(ControlId(1)).unwrap().name, "Mic");
    // ids are never reused
    let out = r.run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "Tone", "kind": "slider" }),
    );
    assert_eq!(out["control"], 2);
}

#[test]
fn control_values_are_automation_targets() {
    let mut r = Rig::new();
    r.run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "Volume", "kind": "knob", "default": 0.25 }),
    );
    let target = ParamPath::ChannelParam(ChannelId(0), "ctl.0".into());
    assert_eq!(target.model_value(r.s.project()), Some(0.25));
    r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": 0, "value": 0.75 }),
    );
    assert_eq!(target.model_value(r.s.project()), Some(0.75));
}

#[test]
fn script_set_is_one_undo_step_for_its_author_and_script_log_reads_it() {
    let mut r = Rig::new();
    r.who = Caller::agent("scripter", Grant::full());
    let out = r.run(
        "sampler.script_set",
        json!({ "instrument": 0, "source": "function on_note(e) end" }),
    );
    assert_eq!(out["language"], "luau");
    assert_eq!(out["file"], "scripts/main.luau");
    assert!(out["note"].as_str().unwrap().contains("M3b/T3"));
    let last = r.s.history().last().unwrap();
    assert_eq!(last.author, Author::Agent("scripter".into()));
    assert_eq!(last.patches.len(), 1);
    assert_eq!(last.patches.0[0].path, ObjectPath::Script(InstrumentId(0)));

    // a ksp script keeps the language through later edits
    r.run(
        "sampler.script_set",
        json!({ "instrument": 0, "source": "on note\nend on", "language": "ksp" }),
    );
    assert_eq!(r.inst().script.as_ref().unwrap().file, "scripts/main.ksp");
    r.run(
        "sampler.script_set",
        json!({ "instrument": 0, "source": "on init\nend on" }),
    );
    let s = r.inst().script.clone().unwrap();
    assert_eq!(
        (s.language, s.source.as_str()),
        (ScriptLanguage::Ksp, "on init\nend on")
    );
    assert!(
        r.err(
            "sampler.script_set",
            json!({ "instrument": 0, "source": "x", "file": "../x.lua" })
        )
        .contains("scripts/")
    );

    // the human's edits are not undone by the agent's undo
    r.who = Caller::human();
    r.run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "Volume", "kind": "knob" }),
    );
    r.s.undo(&Author::Agent("scripter".into()))
        .unwrap()
        .unwrap();
    assert_eq!(r.inst().script.as_ref().unwrap().source, "on note\nend on");
    assert_eq!(r.inst().controls.len(), 1);

    let log = r.run("sampler.script_log", json!({ "instrument": 0 }));
    assert_eq!(log["script"]["language"], "ksp");
    assert!(log["script"]["note"].as_str().unwrap().contains("M3b/T5"));
    assert_eq!(log["instances"], json!([]), "no engine in this host");
    assert_eq!(log["errors"], json!([]), "nothing ran, nothing failed");

    r.run(
        "sampler.script_set",
        json!({ "instrument": 0, "remove": true }),
    );
    assert!(r.inst().script.is_none());
    assert!(
        r.err(
            "sampler.script_set",
            json!({ "instrument": 0, "remove": true })
        )
        .contains("no script")
    );
    let log = r.run("sampler.script_log", json!({ "instrument": 0 }));
    assert_eq!(log["script"], Value::Null);
}

/// M3b/T2: `reset` returns a control to its default; bindings take the new targets, a curve
/// and a table, and a zone binding to a group-only parameter is refused.
#[test]
fn control_reset_and_the_t2_binding_shapes() {
    let mut r = Rig::new();
    r.run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "Cut", "kind": "knob", "default": 0.25 }),
    );
    r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": 0, "value": 0.9 }),
    );
    let out = r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": 0, "reset": true }),
    );
    assert_eq!(out, json!({ "control": 0, "value": 0.25 }));
    assert!(
        r.err(
            "sampler.control_set",
            json!({ "instrument": 0, "control": 0, "reset": true, "value": 0.5 })
        )
        .contains("not both")
    );
    r.run(
        "sampler.control_bind",
        json!({ "instrument": 0, "control": 0, "add": [
            { "target": { "kind": "group", "group": 0, "param": "cutoff" },
              "from": 200, "to": 8000, "curve": "exponential" },
            { "target": { "kind": "lfo", "group": 0, "lfo": 0, "param": "rate" },
              "from": 0.5, "to": 8 },
            { "target": { "kind": "zone", "zone": 0, "param": "fine" },
              "from": 0, "to": 0, "points": [[0, -20], [0.5, 0], [1, 20]] } ] }),
    );
    let c = r.inst().control(ControlId(0)).unwrap();
    assert_eq!(c.bindings[0].curve, BindCurve::Exponential);
    assert_eq!(c.bindings[2].map_normalised(0.25), -10.0);
    assert!(
        r.err(
            "sampler.control_bind",
            json!({ "instrument": 0, "control": 0, "add": [
                { "target": { "kind": "zone", "zone": 0, "param": "cutoff" }, "from": 0, "to": 1 } ] })
        )
        .contains("zone binding")
    );
}

/// A host whose one playing instance reported persistent values.
struct PersistHost {
    null: NullHost,
    values: Option<std::collections::BTreeMap<String, Value>>,
}

impl Host for PersistHost {
    fn transport(&mut self, cmd: TransportCmd) -> CmdResult<TransportState> {
        self.null.transport(cmd)
    }

    fn transport_state(&self) -> TransportState {
        self.null.transport_state()
    }

    fn render(&mut self, project: &Project, request: &RenderRequest) -> CmdResult<RenderReport> {
        self.null.render(project, request)
    }

    fn resolve_path(&self, path: &str, access: FileAccess) -> CmdResult<std::path::PathBuf> {
        self.null.resolve_path(path, access)
    }

    fn ui(&mut self, request: UiRequest) -> CmdResult<()> {
        self.null.ui(request)
    }

    fn script_status(&self, _: &Project, _: InstrumentId, _: bool) -> CmdResult<ScriptStatus> {
        Ok(ScriptStatus {
            instances: vec![ScriptInstanceStatus {
                channel: ChannelId(0),
                running: true,
                lines: Vec::new(),
                total: 0,
                script_underruns: 0,
                latency_frames: 0,
                persistent: self.values.clone(),
                told_controls: Default::default(),
            }],
        })
    }
}

#[test]
fn script_persist_writes_reported_values_back_once() {
    let mut r = Rig::new();
    r.run(
        "sampler.script_set",
        json!({ "instrument": 0, "language": "ksp",
                "source": "on init\n  declare ui_knob $Tone (0, 100, 1)\n  make_persistent($Tone)\nend on" }),
    );
    let mut h = PersistHost {
        null: NullHost::default(),
        values: None,
    };
    let run = |h: &mut PersistHost, s: &mut Session| {
        s.execute(
            &Caller::human(),
            Request::new("sampler.script_persist", json!({ "instrument": 0 })),
            h,
        )
        .unwrap()
        .result
    };
    let out = run(&mut h, &mut r.s);
    assert_eq!(out["written"], false, "{out}");
    h.values = Some([("Tone".to_string(), json!(42))].into());
    let undo_before = r.s.history().len();
    let out = run(&mut h, &mut r.s);
    assert_eq!(out["written"], true, "{out}");
    assert_eq!(
        r.inst().script.as_ref().unwrap().persistent["Tone"],
        json!(42)
    );
    assert_eq!(r.s.history().len(), undo_before + 1, "one undo step");
    // the same values again: nothing is written, no undo step
    let out = run(&mut h, &mut r.s);
    assert_eq!(out["written"], false, "{out}");
    assert_eq!(r.s.history().len(), undo_before + 1);
    // script_set keeps them
    r.run(
        "sampler.script_set",
        json!({ "instrument": 0, "source": "on init\n  declare ui_knob $Tone (0, 100, 1)\nend on" }),
    );
    assert_eq!(
        r.inst().script.as_ref().unwrap().persistent["Tone"],
        json!(42)
    );
    assert!(
        r.err("sampler.script_persist", json!({ "instrument": 0, "x": 1 }))
            .contains("unknown field")
    );
}

/// What a save writes for a persistent widget bound to a control: the script's own value
/// only while the script knew the value the control has now. A report made before the
/// latest move must not put the old value back.
#[test]
fn a_save_never_puts_an_older_value_over_a_moved_control() {
    use super::file::{LivePersistent, persist_into};
    let mut r = Rig::new();
    set_ksp(
        &mut r,
        "on init\n  declare ui_knob $Tone (0, 100, 1)\n  make_persistent($Tone)\nend on",
    );
    let id = named(&r, "Tone").id;
    r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": id, "value": 42 }),
    );
    let saved = |r: &Rig, value: i64, told: Option<f32>| {
        let mut inst = r.inst().clone();
        let live = LivePersistent {
            values: [("Tone".to_string(), json!(value))].into(),
            told: told.map(|v| (id, v)).into_iter().collect(),
        };
        persist_into(&mut inst, live);
        inst.control_named("Tone").unwrap().value
    };
    assert_eq!(saved(&r, 0, Some(0.0)), 42.0, "reported before the move");
    assert_eq!(saved(&r, 90, Some(90.0)), 42.0, "it is automated to 90");
    assert_eq!(saved(&r, 0, None), 42.0, "a control the script never knew");
    assert_eq!(saved(&r, 40, Some(42.0)), 40.0, "the script's own value");
}

// ------------------------------------------------- KSP widgets become controls (M3b/T6)

const F19: &str = include_str!("../../../ph-script/tests/fixtures/ksp/19_ui_widgets.ksp");

fn set_ksp(r: &mut Rig, src: &str) -> Value {
    r.run(
        "sampler.script_set",
        json!({ "instrument": 0, "language": "ksp", "source": src }),
    )
}

fn named<'a>(r: &'a Rig, name: &str) -> &'a Control {
    r.inst()
        .control_named(name)
        .unwrap_or_else(|| panic!("a control {name}"))
}

#[test]
fn ksp_widgets_become_controls_in_the_scripts_undo_step() {
    let mut r = Rig::new();
    let steps = r.s.history().len();
    let out = set_ksp(&mut r, F19);
    let c = &out["controls"];
    assert_eq!(
        c["created"],
        json!(["Spread", "Depth", "Mode", "Hold", "Trigger", "Info"]),
        "{out}"
    );
    assert_eq!(c["skin"], "none", "nothing is placed: the generic panel");
    let spread = named(&r, "Spread");
    assert_eq!(spread.kind, ControlKind::Knob);
    assert_eq!(
        (spread.min, spread.max, spread.default, spread.value),
        (0.0, 100.0, 20.0, 20.0)
    );
    assert_eq!(spread.display.unit, ControlUnit::Percent);
    assert_eq!(spread.display.steps, Some(101), "integer positions");
    let depth = named(&r, "Depth");
    assert_eq!(
        (depth.kind, depth.min, depth.max, depth.value),
        (ControlKind::Slider, -50.0, 50.0, 0.0)
    );
    let mode = named(&r, "Mode");
    assert_eq!(mode.kind, ControlKind::Menu);
    assert_eq!(mode.display.labels, ["Narrow", "Wide", "Huge"]);
    assert_eq!((mode.min, mode.max, mode.value), (0.0, 2.0, 0.0));
    assert_eq!(named(&r, "Hold").kind, ControlKind::Switch);
    assert_eq!(named(&r, "Trigger").kind, ControlKind::Button);
    let info = named(&r, "Info");
    assert_eq!(info.kind, ControlKind::Label);
    assert_eq!(info.label, "ready", "set_text in on persistence_changed");
    // the knob's display ratio has no place in the model: a note
    let notes = c["skipped"].to_string();
    assert!(notes.contains("divided by 10"), "{notes}");
    assert_eq!(
        r.s.history().len(),
        steps + 1,
        "script and controls: one step"
    );
    r.s.undo(&Author::Human).unwrap().unwrap();
    assert!(r.inst().controls.is_empty() && r.inst().script.is_none());
    r.s.redo(&Author::Human).unwrap().unwrap();
    assert_eq!(r.inst().controls.len(), 6);
}

#[test]
fn reapplying_a_ksp_script_keeps_control_values_ids_and_controllers() {
    let mut r = Rig::new();
    set_ksp(&mut r, F19);
    let spread = named(&r, "Spread").id;
    let mode = named(&r, "Mode").id;
    r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": spread, "value": 70, "set": { "cc": 74 } }),
    );
    r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": mode, "value": 2 }),
    );
    let depth = named(&r, "Depth").id;
    r.run(
        "sampler.control_set",
        json!({ "instrument": 0, "control": depth, "value": 40 }),
    );
    // the same script with Depth narrowed, Hold gone and a new knob
    let src = F19
        .replace("ui_slider $Depth (-50, 50)", "ui_slider $Depth (-10, 10)")
        .replace(
            "    declare ui_switch $Hold\n",
            "    declare ui_knob $Air (0, 10, 1)\n",
        )
        .replace("    make_persistent($Hold)\n", "")
        .replace(
            "on ui_control ($Hold)\n    message(\"hold \" & $Hold)\nend on\n",
            "",
        );
    let out = set_ksp(&mut r, &src);
    let c = &out["controls"];
    assert_eq!(c["created"], json!(["Air"]), "{out}");
    assert_eq!(c["no_longer_declared"], json!(["Hold"]), "{out}");
    let s = named(&r, "Spread");
    assert_eq!((s.id, s.value, s.cc), (spread, 70.0, Some(74)), "kept");
    assert_eq!((named(&r, "Mode").id, named(&r, "Mode").value), (mode, 2.0));
    let d = named(&r, "Depth");
    assert_eq!((d.id, d.min, d.max, d.value), (depth, -10.0, 10.0, 10.0));
    assert!(
        r.inst().control_named("Hold").is_some(),
        "never removed by a re-apply"
    );
    // a control that differs only in case is the widget's (the script binds it that way)
    let mut r = Rig::new();
    r.run(
        "sampler.control_add",
        json!({ "instrument": 0, "name": "spread", "kind": "knob", "min": 0, "max": 100,
                "default": 5 }),
    );
    let out = set_ksp(&mut r, F19);
    assert_eq!(out["controls"]["updated"][0], "spread", "{out}");
    assert!(r.inst().control_named("Spread").is_none());
    assert_eq!(named(&r, "spread").value, 5.0, "the control's value wins");
}

#[test]
fn ksp_widgets_without_a_control_kind_are_reported() {
    let mut r = Rig::new();
    let out = set_ksp(
        &mut r,
        "on init\n  declare ui_table %Steps[8] (2, 2, 100)\n  declare ui_xy ?Pad[2]\n  declare ui_menu $Empty\n  declare ui_knob $Ok (0, 10, 1)\nend on\n",
    );
    let c = &out["controls"];
    assert_eq!(c["created"], json!(["Ok"]), "{out}");
    let notes = c["skipped"].as_array().unwrap();
    let whats: Vec<&str> = notes.iter().map(|n| n["what"].as_str().unwrap()).collect();
    assert_eq!(whats, ["ksp:ui_table", "ksp:ui_xy", "ksp:ui_menu"], "{out}");
    assert!(notes.iter().all(|n| n["kind"] == "skipped"), "{out}");
    assert!(notes[0]["detail"].as_str().unwrap().starts_with("line 2:"));
    // a script that does not compile is stored; the controls stay as they were
    // a parameter this build does not know (`_GRID_*`) is logged, not a compile error
    let out = set_ksp(
        &mut r,
        "on init\n  declare ui_knob $Ok (0, 10, 1)\n  set_control_par(get_ui_id($Ok), $CONTROL_PAR_GRID_X, 2)\nend on\n",
    );
    assert!(out["controls"]["error"].is_null(), "{out}");
    assert_eq!(out["controls"]["updated"], json!([]), "{out}");
    let out = set_ksp(&mut r, "on init\n  declare ui_knob $Ok (0, 10\nend on\n");
    assert!(out["controls"]["error"].is_string(), "{out}");
    assert_eq!(r.inst().controls.len(), 1);
}

const PLACED: &str = "on init
    declare ui_knob $Cut (0, 1000, 1)
    declare ui_button $Go
    declare ui_slider $Mix (0, 100)
    declare ui_label $Title (3, 1)
    set_text($Title, \"Filter\")
    set_control_par(get_ui_id($Cut), $CONTROL_PAR_POS_X, 20)
    set_control_par(get_ui_id($Cut), $CONTROL_PAR_POS_Y, 40)
    set_control_par(get_ui_id($Go), $CONTROL_PAR_POS_X, 120)
    set_control_par(get_ui_id($Go), $CONTROL_PAR_POS_Y, 40)
    set_control_par(get_ui_id($Go), $CONTROL_PAR_WIDTH, 80)
    set_control_par(get_ui_id($Title), $CONTROL_PAR_POS_X, 20)
    set_control_par(get_ui_id($Title), $CONTROL_PAR_POS_Y, 8)
end on
";

#[test]
fn a_ksp_script_that_places_its_widgets_gets_a_generated_skin() {
    let mut r = Rig::new();
    let out = set_ksp(&mut r, PLACED);
    assert_eq!(out["controls"]["skin"], "generated", "{out}");
    let skin = r.inst().skin.clone().expect("a skin");
    assert_eq!(skin.extra["generated"], json!("ksp"));
    validate_skin(&skin).unwrap();
    // saved and loaded (ui/skin.toml), it is still the generated skin
    let text = ph_formats::skin::skin_to_toml(&skin).unwrap();
    let (back, _) = ph_formats::skin::skin_from_toml(&text).unwrap();
    assert_eq!(back, skin);
    assert!(ph_sampler_formats::ksp_ui::is_generated(&back));
    let at = |name: &str| {
        skin.widgets
            .iter()
            .find(|w| w.control.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("a widget for {name}"))
    };
    let cut = at("Cut");
    assert_eq!(
        (cut.kind.clone(), cut.x, cut.y, cut.width, cut.height),
        (WidgetKind::Knob, 20.0, 40.0, 64.0, 64.0)
    );
    assert_eq!(
        cut.image.as_ref().unwrap().builtin,
        Some(BuiltinImage::Knob)
    );
    let go = at("Go");
    assert_eq!((go.x, go.y, go.width, go.height), (120.0, 40.0, 80.0, 32.0));
    assert_eq!(go.text.as_deref(), Some("Go"));
    let title = skin
        .widgets
        .iter()
        .find(|w| w.text.as_deref() == Some("Filter"))
        .unwrap();
    assert_eq!(
        (
            title.kind.clone(),
            title.x,
            title.y,
            title.width,
            title.height
        ),
        (WidgetKind::Label, 20.0, 8.0, 288.0, 24.0),
        "three grid units"
    );
    // the slider the script did not place: a row under the placed ones
    let mix = at("Mix");
    assert!(mix.y >= cut.y + cut.height, "{mix:?}");
    assert!(skin.width >= go.x + go.width && skin.height >= mix.y + mix.height);
    // without positions the generated skin goes: the generic panel shows the controls
    let plain = PLACED
        .lines()
        .filter(|l| !l.contains("POS_") && !l.contains("WIDTH"))
        .collect::<Vec<_>>()
        .join("\n");
    let out = set_ksp(&mut r, &plain);
    assert_eq!(out["controls"]["skin"], "removed", "{out}");
    assert!(r.inst().skin.is_none());
    // a skin the person writes (even from the generated one) is theirs: a re-apply keeps it
    set_ksp(&mut r, PLACED);
    let mut own = r.inst().skin.clone().unwrap();
    own.widgets.retain(|w| w.control.as_deref() != Some("Mix"));
    r.run(
        "sampler.skin_set",
        json!({ "instrument": 0, "skin": serde_json::to_value(&own).unwrap() }),
    );
    assert!(
        !r.inst()
            .skin
            .as_ref()
            .unwrap()
            .extra
            .contains_key("generated")
    );
    let kept = r.inst().skin.clone();
    let out = set_ksp(&mut r, &format!("{PLACED}\n"));
    assert_eq!(out["controls"]["skin"], "kept", "{out}");
    assert_eq!(r.inst().skin, kept);
}
