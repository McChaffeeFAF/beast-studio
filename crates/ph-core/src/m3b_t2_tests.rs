//! M3b/T2: binding curves and tables, the new binding targets, and their checks.

use crate::*;

fn knob() -> Control {
    Control::new("K", ControlKind::Knob, 0.0, 10.0)
}

fn group(param: BindParam) -> BindingTarget {
    BindingTarget::Group {
        group: GroupId(1),
        param,
    }
}

#[test]
fn bindings_map_linearly_exponentially_and_through_a_table() {
    let k = knob();
    let lin = ControlBinding::new(group(BindParam::Volume), -24.0, 0.0);
    assert_eq!(lin.map(&k, 5.0), -12.0);
    assert_eq!(lin.map(&k, 20.0), 0.0, "clamped to the range");
    let mut exp = ControlBinding::new(group(BindParam::Cutoff), 100.0, 10_000.0);
    exp.curve = BindCurve::Exponential;
    assert!(
        (exp.map(&k, 5.0) - 1000.0).abs() < 1e-2,
        "{}",
        exp.map(&k, 5.0)
    );
    assert_eq!(exp.map(&k, 0.0), 100.0);
    let mut table = ControlBinding::new(group(BindParam::Cutoff), 60.0, 22_000.0);
    table.points = vec![[0.0, 60.0], [0.5, 1000.0], [1.0, 22_000.0]];
    assert_eq!(table.map(&k, 5.0), 1000.0);
    assert_eq!(table.map(&k, 2.5), 530.0);
    assert_eq!(table.map(&k, 10.0), 22_000.0);
    // outside the table's x range the end values hold
    let mut held = ControlBinding::new(group(BindParam::Volume), 0.0, 0.0);
    held.points = vec![[0.25, -6.0], [0.75, -3.0]];
    assert_eq!(held.map_normalised(0.0), -6.0);
    assert_eq!(held.map_normalised(1.0), -3.0);
    assert_eq!(held.map_normalised(0.5), -4.5);
}

#[test]
fn binding_checks() {
    let ok = |b: ControlBinding| validate_binding(&b);
    let mut e = ControlBinding::new(group(BindParam::Cutoff), 0.0, 100.0);
    e.curve = BindCurve::Exponential;
    assert!(ok(e).is_err(), "exponential from 0");
    let mut t = ControlBinding::new(group(BindParam::Volume), 0.0, 1.0);
    t.points = vec![[0.5, 1.0], [0.25, 2.0]];
    assert!(ok(t.clone()).is_err(), "falling x");
    t.points = vec![[0.5, 1.0]];
    assert!(ok(t).is_err(), "one point");
    let z = ControlBinding::new(
        BindingTarget::Zone {
            zone: ZoneId(1),
            param: BindParam::Cutoff,
        },
        0.0,
        1.0,
    );
    assert!(ok(z).is_err(), "zones have no filter");
    let z = ControlBinding::new(
        BindingTarget::Zone {
            zone: ZoneId(1),
            param: BindParam::Fine,
        },
        -50.0,
        50.0,
    );
    assert!(ok(z).is_ok());
    let l = ControlBinding::new(
        BindingTarget::Lfo {
            group: GroupId(1),
            lfo: 4,
            param: LfoParam::Rate,
        },
        1.0,
        2.0,
    );
    assert!(ok(l).is_err(), "four LFOs a group");
}

/// LFO and effect targets name a group: they follow it on insert (fresh ids), refuse a
/// missing group, and keep the group from being deleted while they bind it.
#[test]
fn lfo_and_effect_targets_follow_their_group() {
    let mut inst = HausInstrument::new("I");
    let mut g = Group::new("G");
    g.id = GroupId(9);
    g.lfos.push(Lfo {
        shape: LfoShape::Sine,
        rate: 1.0,
        delay: 0.0,
        fade: 0.0,
    });
    g.effects.push(GroupEffect {
        name: "eq".into(),
        params: Default::default(),
        bypass: false,
        mix: 1.0,
    });
    inst.groups.insert(g.id, g);
    let mut c = Control::new("Rate", ControlKind::Knob, 0.0, 1.0);
    c.id = ControlId(3);
    c.bindings.push(ControlBinding::new(
        BindingTarget::Lfo {
            group: GroupId(9),
            lfo: 0,
            param: LfoParam::Rate,
        },
        0.5,
        8.0,
    ));
    c.bindings.push(ControlBinding::new(
        BindingTarget::Effect {
            group: GroupId(9),
            slot: 0,
            param: "gain".into(),
        },
        -6.0,
        6.0,
    ));
    inst.controls.insert(c.id, c);
    let p = Project::default();
    let mut e = Edit::new(&p);
    let id = e.add_instrument(inst).unwrap();
    let p = e.finish().0;
    let i = p.instrument(id).unwrap();
    let gid = *i.groups.keys().next().unwrap();
    let c = i.controls.values().next().unwrap();
    assert!(c.bindings.iter().all(|b| b.target.group() == Some(gid)));
    assert_eq!(i.controls_binding_group(gid).count(), 1);
    // remove_group unbinds first, so it succeeds and the control keeps no binding
    let mut e = Edit::new(&p);
    e.remove_group(id, gid).unwrap();
    let p2 = e.finish().0;
    assert!(
        p2.instrument(id)
            .unwrap()
            .controls
            .values()
            .next()
            .unwrap()
            .bindings
            .is_empty()
    );
    // a binding to a missing group is refused
    let mut bad = Control::new("Bad", ControlKind::Knob, 0.0, 1.0);
    bad.bindings.push(ControlBinding::new(
        BindingTarget::Effect {
            group: GroupId(999),
            slot: 0,
            param: "gain".into(),
        },
        0.0,
        1.0,
    ));
    assert!(Edit::new(&p).add_control(id, bad).is_err());
}

#[test]
fn new_binding_fields_are_optional_in_saved_form() {
    let b = ControlBinding::new(group(BindParam::FilterEnvDepth), 0.0, 1200.0);
    let v = serde_json::to_value(&b).unwrap();
    assert_eq!(
        v,
        serde_json::json!({ "target": { "kind": "group", "group": 1, "param": "filter_env_depth" }, "from": 0.0, "to": 1200.0 })
    );
    let back: ControlBinding = serde_json::from_value(v).unwrap();
    assert_eq!(back, b);
}
