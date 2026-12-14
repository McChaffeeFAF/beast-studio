//! M3b/T2: control bindings in the sampler on its own.

use super::*;

/// A one-zone instrument (a constant 0.5 sample, held) with a 0..1 knob bound by `b`.
fn knobbed(b: ControlBinding, env: Envelope) -> HausSampler {
    let mut z = zone(0, (0, 127), 60);
    z.one_shot = false;
    let mut g = Group::new("g");
    g.amp_env = env;
    build(vec![g], vec![(z, data(96_000, 0.5))], |i| {
        let mut c = Control::new("K", ControlKind::Knob, 0.0, 1.0);
        c.id = ControlId(0);
        c.bindings.push(b);
        i.controls.insert(c.id, c);
    })
}

fn knob(frame: u32, value: f64) -> Event {
    Event {
        frame,
        kind: EventKind::Param {
            // after volume, pan, transpose
            id: ParamId(3),
            value,
        },
    }
}

/// An envelope stage applies to notes that start after the move; a sounding note keeps the
/// envelope it started with.
#[test]
fn envelope_bindings_apply_to_new_notes() {
    let env = Envelope {
        attack: 0.01,
        ..Envelope::default()
    };
    let b = ControlBinding::new(
        BindingTarget::Group {
            group: GroupId(0),
            param: BindParam::Attack,
        },
        0.01,
        0.1,
    );
    let mut fixed = knobbed(b.clone(), env.clone());
    let a = render(&mut fixed, &[on(0, 1, 60, 1.0)], 4000, 64, 1);
    let mut moved = knobbed(b, env);
    let m = render(
        &mut moved,
        &[on(0, 1, 60, 1.0), knob(100, 1.0)],
        4000,
        64,
        1,
    );
    assert_eq!(a[0], m[0], "the sounding note keeps its 10 ms attack");
    // a new note after the move rises over 100 ms: at 10 ms it is a tenth of the way up
    let n = render(&mut moved, &[on(0, 2, 72, 1.0)], 4000, 64, 1);
    let early = n[0][480] - m[0][3999];
    assert!(
        (early - 0.05).abs() < 2e-3,
        "the new note's attack is 100 ms: {early}"
    );
}

/// Volume, pan and gain bindings follow the control while a note sounds, at the voice's
/// next control update.
#[test]
fn voice_level_bindings_follow_a_sounding_note() {
    let b = ControlBinding::new(
        BindingTarget::Zone {
            zone: ZoneId(0),
            param: BindParam::Gain,
        },
        1.0,
        0.0,
    );
    let mut s = knobbed(b, Envelope::default());
    let out = render(&mut s, &[on(0, 1, 60, 1.0), knob(320, 0.5)], 1000, 64, 1);
    assert_eq!(out[0][100], 0.5, "full level before the move");
    assert!(
        (out[0][900] - 0.25).abs() < 1e-6,
        "half after: {}",
        out[0][900]
    );
}
