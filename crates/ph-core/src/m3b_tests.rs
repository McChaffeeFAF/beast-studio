//! M3b/T0: instrument controls, the script object, the decision-2 fields and the KSP
//! kept-text rule.

use crate::*;
use serde_json::json;

/// An instrument file's view: one group (file id 7), two zones (file ids 100, 101), a gain
/// knob bound to the group and a pan knob bound to zone 101, a menu, and a script.
fn scripted() -> HausInstrument {
    let mut inst = HausInstrument::new("Keys");
    let mut g = Group::new("Main");
    g.id = GroupId(7);
    inst.groups.insert(g.id, g);
    for (i, key) in [48u8, 60].iter().enumerate() {
        let mut z = Zone::new(
            GroupId(7),
            SampleRef::File(format!("samples/{key}.wav")),
            KeyRange {
                lo: key - 5,
                hi: key + 6,
            },
            *key,
        );
        z.id = ZoneId(100 + i as u32);
        inst.zones.insert(z.id, z);
    }
    let mut gain = Control::new("Volume", ControlKind::Knob, 0.0, 1.0);
    gain.id = ControlId(40);
    gain.value = 0.8;
    gain.default = 0.8;
    gain.cc = Some(7);
    gain.bindings.push(ControlBinding {
        target: BindingTarget::Group {
            group: GroupId(7),
            param: BindParam::Gain,
        },
        from: 0.0,
        to: 1.0,
    });
    gain.bindings.push(ControlBinding {
        target: BindingTarget::Script {
            variable: "level".into(),
        },
        from: 0.0,
        to: 127.0,
    });
    inst.controls.insert(gain.id, gain);
    let mut pan = Control::new("Pan_Hi", ControlKind::Slider, -1.0, 1.0);
    pan.id = ControlId(41);
    pan.default = 0.0;
    pan.value = 0.0;
    pan.display.unit = ControlUnit::Pan;
    pan.bindings.push(ControlBinding {
        target: BindingTarget::Zone {
            zone: ZoneId(101),
            param: BindParam::Pan,
        },
        from: -1.0,
        to: 1.0,
    });
    inst.controls.insert(pan.id, pan);
    let mut menu = Control::new("Mode", ControlKind::Menu, 0.0, 2.0);
    menu.id = ControlId(42);
    menu.display.labels = vec!["Soft".into(), "Mid".into(), "Hard".into()];
    inst.controls.insert(menu.id, menu);
    inst.script = Some(InstrumentScript::new(
        ScriptLanguage::Luau,
        "function on_note(e) end",
    ));
    inst.ui = vec!["ui/panel.png".into()];
    inst
}

fn added() -> (Project, PatchSet, InstrumentId) {
    let base = Project::empty("m3b");
    let mut ed = Edit::new(&base);
    let id = ed.add_instrument(scripted()).unwrap();
    let (p, set) = ed.finish();
    (p, set, id)
}

#[test]
fn add_instrument_remaps_control_bindings_and_adds_the_script() {
    let (p, set, id) = added();
    let inst = p.instrument(id).unwrap();
    assert_eq!(
        inst.controls.keys().copied().collect::<Vec<_>>(),
        [ControlId(0), ControlId(1), ControlId(2)]
    );
    let gain = inst.control_named("Volume").unwrap();
    assert_eq!(
        gain.bindings[0].target,
        BindingTarget::Group {
            group: GroupId(0),
            param: BindParam::Gain
        }
    );
    let pan = inst.control_named("Pan_Hi").unwrap();
    assert_eq!(
        pan.bindings[0].target,
        BindingTarget::Zone {
            zone: ZoneId(1),
            param: BindParam::Pan
        }
    );
    assert_eq!(p.next_ids.control, 3);
    assert_eq!(inst.script.as_ref().unwrap().file, "scripts/main.luau");
    assert_eq!(inst.ui, ["ui/panel.png"]);
    // controls and the script are their own objects, never inside the instrument's value
    for patch in set.iter() {
        if let ObjectPath::Instrument(_) = patch.path
            && let Some(v) = &patch.after
        {
            assert!(
                v.get("controls").is_none() && v.get("script").is_none(),
                "{v}"
            );
        }
    }
    assert!(set.paths().contains(&ObjectPath::Control(id, ControlId(1))));
    assert!(set.paths().contains(&ObjectPath::Script(id)));
    // replay and undo
    let base = Project::empty("m3b");
    assert_eq!(apply(&base, &set).unwrap(), p);
    let undone = apply(&p, &set.inverse()).unwrap();
    assert!(undone.instruments.is_empty());
    assert_eq!(undone.next_ids, p.next_ids, "undo never frees ids");
}

#[test]
fn new_object_paths_round_trip() {
    for s in ["instrument/3/control/9", "instrument/3/script"] {
        let p: ObjectPath = s.parse().unwrap();
        assert_eq!(p.to_string(), s);
        assert!(!p.is_fixed() && !p.is_order_list());
    }
    for s in [
        "instrument/3/control",
        "instrument/3/script/1",
        "instrument/3/controls/1",
    ] {
        assert!(s.parse::<ObjectPath>().is_err(), "{s}");
    }
    assert_eq!(control_param_id(ControlId(12)), "ctl.12");
    assert_eq!(parse_control_param("ctl.12"), Some(ControlId(12)));
    assert_eq!(parse_control_param("volume"), None);
}

#[test]
fn control_invariants_hold_on_every_patch() {
    let (p, _, id) = added();
    // a second control named like the first
    let mut ed = Edit::new(&p);
    let err = ed
        .add_control(id, Control::new("Volume", ControlKind::Knob, 0.0, 1.0))
        .unwrap_err();
    assert!(err.to_string().contains("already used"), "{err}");
    // a binding to a group of another instrument / a missing group
    let mut c = Control::new("Cut", ControlKind::Knob, 0.0, 1.0);
    c.bindings.push(ControlBinding {
        target: BindingTarget::Group {
            group: GroupId(99),
            param: BindParam::Cutoff,
        },
        from: 200.0,
        to: 8000.0,
    });
    assert!(Edit::new(&p).add_control(id, c).is_err());
    // names follow the identifier rule
    for bad in ["", "1x", "with space", "é"] {
        let c = Control::new(bad, ControlKind::Knob, 0.0, 1.0);
        assert!(Edit::new(&p).add_control(id, c).is_err(), "{bad:?}");
    }
    // a menu's range follows its labels; buttons run 0..1
    let mut m = Control::new("M", ControlKind::Menu, 0.0, 3.0);
    m.display.labels = vec!["a".into(), "b".into()];
    assert!(Edit::new(&p).add_control(id, m).is_err());
    assert!(
        Edit::new(&p)
            .add_control(id, Control::new("B", ControlKind::Button, 0.0, 2.0))
            .is_err()
    );
    // a raw delete of a bound group or zone is refused...
    let mut ed = Edit::new(&p);
    for z in [ZoneId(0), ZoneId(1)] {
        ed.put(ObjectPath::Zone(id, z), None).ok();
    }
    assert!(ed.put(ObjectPath::Group(id, GroupId(0)), None).is_err());
    let mut ed = Edit::new(&p);
    assert!(ed.put(ObjectPath::Zone(id, ZoneId(1)), None).is_err());
    // ...but the helpers drop the bindings first, as one undoable edit
    let mut ed = Edit::new(&p);
    ed.remove_zone(id, ZoneId(1)).unwrap();
    let (q, set) = ed.finish();
    assert!(
        q.instrument(id)
            .unwrap()
            .control(ControlId(1))
            .unwrap()
            .bindings
            .is_empty()
    );
    assert_eq!(apply(&q, &set.inverse()).unwrap(), p);
    let mut ed = Edit::new(&p);
    ed.remove_group(id, GroupId(0)).unwrap();
    let (q, set) = ed.finish();
    let inst = q.instrument(id).unwrap();
    assert!(inst.groups.is_empty() && inst.zones.is_empty());
    assert_eq!(
        inst.control(ControlId(0)).unwrap().bindings.len(),
        1,
        "the script binding stays"
    );
    assert_eq!(apply(&q, &set.inverse()).unwrap(), p);
    // an instrument goes with its controls and script
    let mut ed = Edit::new(&p);
    ed.remove_instrument(id).unwrap();
    let (q, set) = ed.finish();
    assert!(q.instruments.is_empty());
    assert_eq!(apply(&q, &set.inverse()).unwrap(), p);
    // ...and a raw header delete with controls left is refused
    let mut ed = Edit::new(&p);
    for z in [ZoneId(0), ZoneId(1)] {
        ed.remove_zone(id, z).unwrap();
    }
    ed.remove_group(id, GroupId(0)).unwrap();
    assert!(ed.put(ObjectPath::Instrument(id), None).is_err());
}

#[test]
fn control_values_snap_and_drive_the_automation_model_value() {
    let (p, _, id) = added();
    let mut ed = Edit::new(&p);
    assert_eq!(ed.set_control_value(id, ControlId(2), 1.4).unwrap(), 1.0);
    assert_eq!(ed.set_control_value(id, ControlId(0), 7.0).unwrap(), 1.0);
    let ch = ed
        .add_channel(
            "Keys",
            InstrumentSpec::MultiSampler {
                library: None,
                instrument: Some(id),
                params: Default::default(),
            },
        )
        .unwrap();
    let (q, set) = ed.finish();
    assert_eq!(
        set.len(),
        4,
        "two control patches, the channel and its order"
    );
    let target = ParamPath::ChannelParam(ch, "ctl.0".into());
    assert_eq!(target.model_value(&q), Some(1.0));
    assert_eq!(
        ParamPath::ChannelParam(ch, "ctl.77".into()).model_value(&q),
        None
    );
    let mut stepped = Control::new("S", ControlKind::Knob, 0.0, 10.0);
    stepped.display.steps = Some(3);
    assert_eq!(stepped.snap(3.0), 5.0);
    assert_eq!(stepped.from_normalised(0.9), 10.0);
    let b = ControlBinding {
        target: BindingTarget::Instrument {
            param: BindParam::Volume,
        },
        from: -24.0,
        to: 0.0,
    };
    assert_eq!(b.map(&stepped, 5.0), -12.0);
}

#[test]
fn the_script_is_one_patch_and_its_file_stays_in_scripts() {
    let (p, _, id) = added();
    let mut ed = Edit::new(&p);
    let mut s = InstrumentScript::new(ScriptLanguage::Luau, "-- v2");
    ed.set_script(id, Some(s.clone())).unwrap();
    let (q, set) = ed.finish();
    assert_eq!(set.len(), 1);
    assert_eq!(set.0[0].path, ObjectPath::Script(id));
    assert_eq!(
        set.0[0].after,
        Some(json!({ "language": "luau", "file": "scripts/main.luau", "source": "-- v2" }))
    );
    assert_eq!(apply(&q, &set.inverse()).unwrap(), p);
    for bad in [
        "main.luau",
        "scripts/../x.luau",
        "scripts\\x",
        "C:/scripts/x",
    ] {
        s.file = bad.into();
        assert!(
            Edit::new(&p).set_script(id, Some(s.clone())).is_err(),
            "{bad}"
        );
    }
    s.file = "scripts/legato.luau".into();
    s.source = "x".repeat(MAX_SCRIPT_BYTES + 1);
    assert!(Edit::new(&p).set_script(id, Some(s)).is_err());
    let mut ed = Edit::new(&p);
    ed.set_script(id, None).unwrap();
    assert!(ed.project().instrument(id).unwrap().script.is_none());
    // ui files stay under ui/
    let mut ed = Edit::new(&p);
    assert!(
        ed.update_instrument(id, |i| i.ui = vec!["../x.png".into()])
            .is_err()
    );
}

#[test]
fn older_instruments_serialise_exactly_as_before() {
    let mut inst = HausInstrument::new("Old");
    let mut g = Group::new("g");
    g.id = GroupId(0);
    inst.groups.insert(g.id, g);
    let z = Zone::new(
        GroupId(0),
        SampleRef::File("a.wav".into()),
        KeyRange::ALL,
        60,
    );
    inst.zones.insert(z.id, z);
    let v = serde_json::to_value(&inst).unwrap();
    for key in ["controls", "script", "ui"] {
        assert!(v.get(key).is_none(), "{key}");
    }
    assert!(v["zones"]["0"].get("cc_trigger").is_none());
    assert!(
        serde_json::to_value(NextIds::default())
            .unwrap()
            .get("control")
            .is_none()
    );
    let back: HausInstrument = serde_json::from_value(v).unwrap();
    assert_eq!(back, inst);
}

#[test]
fn decision_two_fields_validate_and_serialise() {
    let mut z = Zone::new(
        GroupId(0),
        SampleRef::File("a.wav".into()),
        KeyRange::ALL,
        60,
    );
    z.trigger = ZoneTrigger::Legato;
    z.cc_trigger = Some(CcTrigger {
        controller: 64,
        lo: 0.5,
        hi: 1.0,
    });
    validate_zone(&z).unwrap();
    let v = serde_json::to_value(&z).unwrap();
    assert_eq!(v["trigger"], json!("legato"));
    assert_eq!(
        v["cc_trigger"],
        json!({ "controller": 64, "lo": 0.5, "hi": 1.0 })
    );
    z.cc_trigger = Some(CcTrigger {
        controller: 64,
        lo: 0.9,
        hi: 0.1,
    });
    assert!(validate_zone(&z).is_err());
    assert_eq!(
        serde_json::to_value(ZoneTrigger::First).unwrap(),
        json!("first")
    );
    assert_eq!(
        serde_json::to_value(ModTarget::Amplitude).unwrap(),
        json!("amplitude")
    );
}

#[test]
fn kept_ksp_text_becomes_the_script_and_protected_text_a_note() {
    let mut inst = HausInstrument::new("K");
    inst.extra
        .insert(KSP_SCRIPT_KEY.into(), "on note\nend on".into());
    inst.import_notes.push(ImportNote {
        kind: ImportNoteKind::Kept,
        what: KSP_SCRIPT_KEY.into(),
        detail: "kept".into(),
        count: 1,
    });
    assert!(ksp_script_from_extra(&mut inst));
    let s = inst.script.as_ref().unwrap();
    assert_eq!(
        (s.language, s.file.as_str(), s.source.as_str()),
        (ScriptLanguage::Ksp, "scripts/main.ksp", "on note\nend on")
    );
    assert!(inst.extra.is_empty());
    assert_eq!(inst.import_notes.len(), 1);
    assert!(inst.import_notes[0].detail.contains("scripts/main.ksp"));
    assert!(!ksp_script_from_extra(&mut inst), "once");

    let mut locked = HausInstrument::new("L");
    locked
        .extra
        .insert(KSP_PROTECTED_KEY.into(), "encrypted".into());
    assert!(ksp_script_from_extra(&mut locked));
    assert!(locked.script.is_none() && locked.extra.is_empty());
    assert_eq!(locked.import_notes[0].kind, ImportNoteKind::Skipped);
    assert_eq!(
        locked.import_notes[0].detail,
        "this script is protected; it does not run (encrypted)"
    );
}
