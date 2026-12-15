//! Behaviour tests for `sampler.skin_set` (M3b/T4).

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
    /// Instrument 0 with a knob "Cutoff", a menu "Mode" and the ui file ui/knob.png.
    fn new() -> Self {
        let mut r = Rig {
            s: Session::new(Arc::new(Registry::with_builtins()), Project::empty("Skins")),
            h: NullHost::default(),
            who: Caller::human(),
        };
        r.run("sampler.new", json!({ "name": "Keys", "group": "Main" }));
        r.run(
            "sampler.control_add",
            json!({ "instrument": 0, "name": "Cutoff", "kind": "knob" }),
        );
        r.run(
            "sampler.control_add",
            json!({ "instrument": 0, "name": "Mode", "kind": "menu", "labels": ["A", "B"] }),
        );
        // the instrument's ui files come from a loaded folder; set them directly here
        let mut p = (**r.s.project()).clone();
        std::sync::Arc::make_mut(&mut p.instruments)
            .get_mut(&InstrumentId(0))
            .unwrap()
            .ui = vec!["ui/knob.png".into()];
        r.s = Session::new(Arc::new(Registry::with_builtins()), p);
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

fn layout() -> Value {
    json!({
        "width": 400, "height": 200, "background_color": "#203040",
        "background": { "builtin": "background" },
        "widget": [
            { "kind": "knob", "x": 10, "y": 10, "width": 64, "height": 64, "control": "Cutoff",
              "image": { "file": "ui/knob.png", "frames": 32 } },
            { "kind": "menu", "x": 90, "y": 10, "width": 80, "height": 20, "control": "Mode",
              "text_color": "#ffffff" },
            { "kind": "label", "x": 10, "y": 80, "width": 64, "height": 14, "text": "Cutoff" },
            { "kind": "keyboard", "x": 0, "y": 150, "width": 400, "height": 50,
              "colors": [{ "lo": 36, "hi": 48, "color": "#8033aaff" }] }
        ]
    })
}

#[test]
fn skin_set_writes_replaces_and_removes_as_one_undo_step_each() {
    let mut r = Rig::new();
    let before = r.s.history().len();
    let out = r.run(
        "sampler.skin_set",
        json!({ "instrument": 0, "skin": layout() }),
    );
    assert_eq!(
        out,
        json!({ "instrument": 0, "widgets": 4, "warnings": [] })
    );
    assert_eq!(r.s.history().len(), before + 1, "one undo step");
    let s = r.inst().skin.clone().unwrap();
    assert_eq!(s.widgets[0].control.as_deref(), Some("Cutoff"));
    assert_eq!(s.widgets[0].image.as_ref().unwrap().frames, 32);
    assert_eq!(s.background_color, Some(SkinColor::rgb(0x203040)));
    assert_eq!(s.widgets[3].colors[0].color, SkinColor(0x8033_aaff));
    // replace
    let mut small = layout();
    small["widget"].as_array_mut().unwrap().truncate(1);
    r.run(
        "sampler.skin_set",
        json!({ "instrument": 0, "skin": small }),
    );
    assert_eq!(r.inst().skin.as_ref().unwrap().widgets.len(), 1);
    // remove, then undo twice: back to the first layout
    r.run(
        "sampler.skin_set",
        json!({ "instrument": 0, "remove": true }),
    );
    assert_eq!(r.inst().skin, None);
    r.s.undo(&Author::Human).unwrap().unwrap();
    r.s.undo(&Author::Human).unwrap().unwrap();
    assert_eq!(r.inst().skin.as_ref(), Some(&s));
    r.s.undo(&Author::Human).unwrap().unwrap();
    assert_eq!(r.inst().skin, None, "undo removes the skin it wrote");
}

#[test]
fn skin_set_is_sandboxed_and_strict() {
    let mut r = Rig::new();
    let mut bad = |f: &dyn Fn(&mut Value), want: &str| {
        let mut l = layout();
        f(&mut l);
        let e = r.err("sampler.skin_set", json!({ "instrument": 0, "skin": l }));
        assert!(e.contains(want), "{want:?} in {e}");
    };
    bad(
        &|l| l["widget"][0]["image"]["file"] = json!("ui/../../etc/passwd"),
        "under ui/",
    );
    bad(
        &|l| l["widget"][0]["image"]["file"] = json!("C:/x.png"),
        "under ui/",
    );
    bad(
        &|l| l["widget"][0]["image"]["file"] = json!("ui/other.png"),
        "not one of",
    );
    bad(
        &|l| l["widget"][0]["control"] = json!("Resonance"),
        "no control named",
    );
    bad(
        &|l| {
            l["widget"][1]
                .as_object_mut()
                .unwrap()
                .remove("control")
                .map(|_| ())
                .unwrap()
        },
        "needs a control",
    );
    bad(
        &|l| l["widget"][0]["kind"] = json!("xy_pad"),
        "unknown kind",
    );
    bad(&|l| l["widget"][0]["colour"] = json!("#fff"), "unknown key");
    bad(&|l| l["width"] = json!(0), "skin size");
    bad(&|l| l["widget"][3]["keys"] = json!([90, 20]), "keys");
    bad(&|l| l["background_color"] = json!("blue"), "#rrggbb");
    let e = r.err("sampler.skin_set", json!({ "instrument": 0 }));
    assert!(e.contains("give a skin"), "{e}");
    let e = r.err(
        "sampler.skin_set",
        json!({ "instrument": 0, "remove": true }),
    );
    assert!(e.contains("has no skin"), "{e}");
    assert_eq!(r.inst().skin, None, "nothing was written");
}

#[test]
fn a_skin_naming_a_removed_control_warns_and_never_blocks() {
    let mut r = Rig::new();
    r.run(
        "sampler.skin_set",
        json!({ "instrument": 0, "skin": layout() }),
    );
    r.run(
        "sampler.control_remove",
        json!({ "instrument": 0, "control": 1 }),
    );
    let w = skin_warnings(r.inst());
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("Mode"), "{w:?}");
}
