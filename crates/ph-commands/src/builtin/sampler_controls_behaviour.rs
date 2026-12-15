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

    fn script_status(&self, _: &Project, _: InstrumentId) -> CmdResult<ScriptStatus> {
        Ok(ScriptStatus {
            instances: vec![ScriptInstanceStatus {
                channel: ChannelId(0),
                running: true,
                lines: Vec::new(),
                total: 0,
                script_underruns: 0,
                latency_frames: 0,
                persistent: self.values.clone(),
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
