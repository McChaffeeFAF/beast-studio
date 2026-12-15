//! M3b/T2: every control binding target plays, through the engine. For each target a group
//! or zone parameter can be bound to (volume, pan, tune, fine, gain; the filter cutoff,
//! resonance and envelope depth; every amp and filter envelope stage; LFO rate and depth;
//! a parameter of an effect in the group's chain) a knob bound to it:
//! - moves the sound (the render at its two ends differs);
//! - driven by automation of `ctl.<id>`, renders bit-identically live and offline across
//!   block, buffer and worker counts;
//! - driven by a controller lane through its learned CC, does the same.
//!
//! Known answers check the mapping for volume, pan and the amplitude route.

use super::*;

/// A tone instrument with a filter (and its envelope), an LFO on pitch and an effect chain
/// (a `filter` effect), on channel 0, playing eight overlapping notes over a second.
fn rich() -> Project {
    let mut e = Edit::new(&Project::empty("controls"));
    let i = e.add_instrument(HausInstrument::new("Rich")).unwrap();
    let mut g = Group::new("tone");
    g.amp_env = Envelope {
        delay: 0.0,
        attack: 0.01,
        hold: 0.0,
        decay: 0.05,
        sustain: 0.8,
        release: 0.05,
    };
    g.filter = Some(Filter {
        kind: FilterKind::LowPass12,
        cutoff: 1500.0,
        resonance: 3.0,
        key_track: 0.0,
        env_depth: 1200.0,
    });
    g.filter_env = Some(Envelope {
        delay: 0.0,
        attack: 0.02,
        hold: 0.0,
        decay: 0.1,
        sustain: 0.4,
        release: 0.08,
    });
    g.lfos.push(Lfo {
        shape: LfoShape::Sine,
        rate: 5.0,
        delay: 0.0,
        fade: 0.0,
    });
    g.effects.push(GroupEffect {
        name: "filter".into(),
        params: [("cutoff".to_string(), 6000.0)].into(),
        bypass: false,
        mix: 1.0,
    });
    let g = e.add_group(i, g).unwrap();
    e.update_instrument(i, |inst| {
        inst.modulation.push(ModRoute {
            source: ModSource::Lfo { index: 0 },
            target: ModTarget::Pitch,
            depth: 40.0,
            curve: ModCurve::Linear,
            group: None,
        })
    })
    .unwrap();
    e.add_zone(
        i,
        Zone::new(g, SampleRef::File("gen:tone".into()), KeyRange::ALL, 69),
    )
    .unwrap();
    let ch = e
        .add_channel(
            "Rich",
            InstrumentSpec::MultiSampler {
                library: None,
                instrument: Some(i),
                params: Default::default(),
            },
        )
        .unwrap();
    let pat = e.add_pattern("Notes").unwrap();
    for s in 0..8u64 {
        let mut n = NoteSpec::new(57 + (s * 5 % 12) as u8, s * STEP, STEP + STEP / 2);
        n.velocity = 0.6 + (s % 2) as f32 * 0.3;
        e.add_note(pat, ch, n).unwrap();
    }
    e.add_clip(0, pat, 0).unwrap();
    e.finish().0
}

/// `rich()` with a 0..1 knob at `value`, learned to CC 20, bound by `binding`.
fn with_knob(binding: ControlBinding, value: f32) -> Project {
    let p = rich();
    let mut e = Edit::new(&p);
    let mut c = Control::new("K", ControlKind::Knob, 0.0, 1.0);
    c.value = value;
    c.cc = Some(20);
    c.bindings.push(binding);
    e.add_control(InstrumentId(0), c).unwrap();
    e.finish().0
}

fn group(param: BindParam) -> BindingTarget {
    BindingTarget::Group {
        group: GroupId(0),
        param,
    }
}

fn zone(param: BindParam) -> BindingTarget {
    BindingTarget::Zone {
        zone: ZoneId(0),
        param,
    }
}

/// Every target, with a range that moves it audibly.
fn targets() -> Vec<(&'static str, ControlBinding)> {
    let lin = ControlBinding::new;
    let exp = |t, from, to| {
        let mut b = ControlBinding::new(t, from, to);
        b.curve = BindCurve::Exponential;
        b
    };
    use BindParam::*;
    vec![
        ("group gain", lin(group(Gain), 1.0, 0.2)),
        ("group volume", lin(group(Volume), 0.0, -18.0)),
        ("group pan", lin(group(Pan), -1.0, 1.0)),
        ("group tune", lin(group(Tune), 0.0, 7.0)),
        ("group fine", lin(group(Fine), -50.0, 50.0)),
        ("group cutoff", exp(group(Cutoff), 200.0, 8000.0)),
        ("group resonance", lin(group(Resonance), 0.0, 24.0)),
        ("filter env depth", lin(group(FilterEnvDepth), 0.0, 3600.0)),
        ("amp delay", lin(group(Delay), 0.0, 0.05)),
        ("amp attack", lin(group(Attack), 0.001, 0.2)),
        ("amp hold", lin(group(Hold), 0.0, 0.1)),
        ("amp decay", lin(group(Decay), 0.01, 0.3)),
        ("amp sustain", lin(group(Sustain), 1.0, 0.2)),
        ("amp release", lin(group(Release), 0.01, 0.4)),
        ("filter delay", lin(group(FilterDelay), 0.0, 0.05)),
        ("filter attack", lin(group(FilterAttack), 0.001, 0.2)),
        ("filter hold", lin(group(FilterHold), 0.0, 0.1)),
        ("filter decay", lin(group(FilterDecay), 0.01, 0.3)),
        ("filter sustain", lin(group(FilterSustain), 1.0, 0.0)),
        ("filter release", lin(group(FilterRelease), 0.01, 0.4)),
        (
            "lfo rate",
            lin(
                BindingTarget::Lfo {
                    group: GroupId(0),
                    lfo: 0,
                    param: LfoParam::Rate,
                },
                0.5,
                12.0,
            ),
        ),
        (
            "lfo depth",
            lin(
                BindingTarget::Lfo {
                    group: GroupId(0),
                    lfo: 0,
                    param: LfoParam::Depth,
                },
                0.0,
                10.0,
            ),
        ),
        (
            "effect cutoff",
            exp(
                BindingTarget::Effect {
                    group: GroupId(0),
                    slot: 0,
                    param: "cutoff".into(),
                },
                300.0,
                12_000.0,
            ),
        ),
        ("zone volume", lin(zone(Volume), 0.0, -18.0)),
        ("zone gain", lin(zone(Gain), 1.0, 0.1)),
        ("zone pan", lin(zone(Pan), 1.0, -1.0)),
        ("zone tune", lin(zone(Tune), 0.0, -5.0)),
        ("zone fine", lin(zone(Fine), 50.0, -50.0)),
        (
            "instrument volume",
            lin(BindingTarget::Instrument { param: Volume }, 0.0, -12.0),
        ),
        (
            "instrument cutoff (every group)",
            exp(BindingTarget::Instrument { param: Cutoff }, 300.0, 9000.0),
        ),
    ]
}

/// Offline at three block sizes and two worker counts, and live at two buffer sizes, all
/// bit-identical; returns the reference.
fn oracle(p: &Project, script: &[(usize, Act)], frames: usize, what: &str) -> [Vec<f32>; 2] {
    let reference = run_offline(p, script, frames, 256, 1);
    for (block, workers) in [(64, 1), (1000, 2)] {
        let off = run_offline(p, script, frames, block, workers);
        assert_bits_eq(&reference, &off, &format!("{what}: offline block {block}"));
    }
    for (buffer, pull, threads) in [(256, 256, 1), (128, 512, 2)] {
        let live = run_sim(p, script, frames, buffer, pull, threads);
        assert_bits_eq(&reference, &live, &format!("{what}: live buffer {buffer}"));
    }
    reference
}

fn play() -> Vec<(usize, Act)> {
    vec![(0, Act::T(TransportCommand::Play))]
}

fn differs(a: &[Vec<f32>; 2], b: &[Vec<f32>; 2]) -> bool {
    a.iter()
        .zip(b)
        .any(|(x, y)| x.iter().zip(y).any(|(u, v)| (u - v).abs() > 1e-4))
}

/// Automation of `ctl.<id>` ramping 0 → 1 over the second, then back to 0 at once.
fn automated(p: &Project) -> Project {
    let id = *p.instruments[&InstrumentId(0)]
        .controls
        .keys()
        .next()
        .unwrap();
    let mut e = Edit::new(p);
    let clip = e
        .add_automation_clip(
            1,
            0,
            4 * PPQ,
            ParamPath::ChannelParam(ChannelId(0), control_param_id(id)),
        )
        .unwrap();
    e.add_point(clip, 0, 0.0, CurveKind::Linear, 0.0).unwrap();
    e.add_point(clip, 2 * PPQ - 1, 1.0, CurveKind::Hold, 0.0)
        .unwrap();
    e.add_point(clip, 2 * PPQ, 0.3, CurveKind::Hold, 0.0)
        .unwrap();
    e.finish().0
}

/// A CC 20 lane in the pattern ramping 0 → 1 over the notes.
fn laned(p: &Project) -> Project {
    let mut e = Edit::new(p);
    let pat = *e.project().patterns.keys().next().unwrap();
    for (tick, value, curve) in [
        (0, 0.0, CurveKind::Linear),
        (6 * STEP, 1.0, CurveKind::Hold),
    ] {
        e.add_cc_point(
            pat,
            ChannelId(0),
            CcPointSpec {
                controller: Controller::Cc(20),
                tick,
                value,
                curve,
                tension: 0.0,
            },
        )
        .unwrap();
    }
    e.finish().0
}

#[test]
fn every_binding_target_moves_the_sound_and_matches_live_and_offline() {
    let frames = SR as usize;
    let plain = run_offline(&rich(), &play(), frames, 256, 1);
    assert!(peak(&plain[0]) > 0.01, "the instrument sounds");
    for (what, b) in targets() {
        let lo = run_offline(&with_knob(b.clone(), 0.0), &play(), frames, 256, 1);
        let hi = run_offline(&with_knob(b.clone(), 1.0), &play(), frames, 256, 1);
        assert!(differs(&lo, &hi), "{what}: the knob moves the sound");
        let knob = with_knob(b, 0.0);
        let a = oracle(
            &automated(&knob),
            &play(),
            frames,
            &format!("{what}, automated"),
        );
        assert!(differs(&a, &lo), "{what}: automation moves it");
        let l = oracle(&laned(&knob), &play(), frames, &format!("{what}, CC lane"));
        assert!(differs(&l, &lo), "{what}: the CC lane moves it");
    }
}

/// Known answers: a zone volume knob at -6.02 dB halves the level; a pan knob hard left
/// leaves the right channel silent; group gain and group volume combine (gain multiplies,
/// volume sets the dB); a control at a binding's saved value changes nothing at all.
#[test]
fn bound_values_known_answers() {
    let frames = SR as usize / 2;
    let plain = run_offline(&rich(), &play(), frames, 256, 1);
    let p0 = peak(&plain[0]);
    let half = 20.0 * 0.5f32.log10();
    let at = |b: ControlBinding, v: f32| run_offline(&with_knob(b, v), &play(), frames, 256, 1);
    let lin = ControlBinding::new;
    let h = at(lin(zone(BindParam::Volume), 0.0, 2.0 * half), 0.5);
    assert!(
        (peak(&h[0]) / p0 - 0.5).abs() < 1e-3,
        "zone volume halves it"
    );
    let left = at(lin(group(BindParam::Pan), -1.0, 1.0), 0.0);
    assert!(peak(&left[1]) < 1e-6, "hard left: the right is silent");
    assert!(peak(&left[0]) > 0.0);
    // at the saved values (0 dB, centre, no tune) every binding is bit-for-bit neutral
    for b in [
        lin(group(BindParam::Volume), 0.0, -12.0),
        lin(zone(BindParam::Pan), 0.0, 1.0),
        lin(zone(BindParam::Tune), 0.0, 12.0),
        lin(
            BindingTarget::Instrument {
                param: BindParam::Fine,
            },
            0.0,
            30.0,
        ),
    ] {
        assert_bits_eq(
            &at(b.clone(), 0.0),
            &plain,
            &format!("{b:?} at its saved value"),
        );
    }
    // gain × volume: a 0.5 gain and a -6.02 dB volume make a quarter
    let p = rich();
    let mut e = Edit::new(&p);
    for (name, b) in [
        ("G", lin(group(BindParam::Gain), 0.5, 0.5)),
        ("V", lin(group(BindParam::Volume), half, half)),
    ] {
        let mut c = Control::new(name, ControlKind::Knob, 0.0, 1.0);
        c.bindings.push(b);
        e.add_control(InstrumentId(0), c).unwrap();
    }
    let q = run_offline(&e.finish().0, &play(), frames, 256, 1);
    assert!((peak(&q[0]) / p0 - 0.25).abs() < 1e-3, "gain × volume");
}

/// The amplitude route (decision 2): CC 11 through `amplitude` at depth 1 scales the level
/// linearly; at depth 0.5 a controller at 0 halves it. Live matches offline with a lane.
#[test]
fn the_amplitude_route_follows_its_controller() {
    let frames = SR as usize / 2;
    let route = |depth: f32| {
        let mut e = Edit::new(&rich());
        e.update_instrument(InstrumentId(0), |i| {
            i.modulation.push(ModRoute {
                source: ModSource::Cc { controller: 11 },
                target: ModTarget::Amplitude,
                depth,
                curve: ModCurve::Linear,
                group: None,
            })
        })
        .unwrap();
        e.finish().0
    };
    let p0 = peak(&run_offline(&rich(), &play(), frames, 256, 1)[0]);
    let silent = run_offline(&route(1.0), &play(), frames, 256, 1);
    assert!(peak(&silent[0]) < 1e-6, "CC 11 at 0, depth 1: silent");
    let half = run_offline(&route(0.5), &play(), frames, 256, 1);
    assert!(
        (peak(&half[0]) / p0 - 0.5).abs() < 1e-3,
        "depth 0.5 at 0: half"
    );
    let mut e = Edit::new(&route(1.0));
    let pat = *e.project().patterns.keys().next().unwrap();
    e.add_cc_point(
        pat,
        ChannelId(0),
        CcPointSpec {
            controller: Controller::Cc(11),
            tick: 0,
            value: 0.5,
            curve: CurveKind::Hold,
            tension: 0.0,
        },
    )
    .unwrap();
    let laned = oracle(&e.finish().0, &play(), frames, "amplitude lane");
    // lanes reach the instrument as 7-bit values: 0.5 is 64/127
    let r = peak(&laned[0]) / p0;
    assert!(
        (r - 64.0 / 127.0).abs() < 1e-3,
        "the lane sets the level: {r}"
    );
}

/// Many effect bindings moving at once: one knob with 12 bindings to the filter effect's
/// cutoff and resonance, automated. At block 1000 that is about 400 parameter moves a block
/// in one slot, more than its first queue holds; the queue is sized at activation and a
/// second value for a parameter at one frame replaces the first, so nothing depends on the
/// block size.
#[test]
fn many_effect_bindings_keep_live_equal_to_offline() {
    let fx = |param: &str| BindingTarget::Effect {
        group: GroupId(0),
        slot: 0,
        param: param.into(),
    };
    let p = rich();
    let mut e = Edit::new(&p);
    let mut c = Control::new("K", ControlKind::Knob, 0.0, 1.0);
    for k in 0..12 {
        let b = if k % 2 == 0 {
            ControlBinding::new(fx("cutoff"), 300.0 + k as f32, 9000.0 - k as f32)
        } else {
            ControlBinding::new(fx("resonance"), 0.0, 0.5 + k as f32 / 100.0)
        };
        c.bindings.push(b);
    }
    e.add_control(InstrumentId(0), c).unwrap();
    let knob = e.finish().0;
    let frames = SR as usize;
    let lo = run_offline(&knob, &play(), frames, 256, 1);
    let a = oracle(
        &automated(&knob),
        &play(),
        frames,
        "12 effect bindings, automated",
    );
    assert!(differs(&a, &lo), "the automation moves the effect");
}
