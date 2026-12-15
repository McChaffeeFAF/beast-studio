//! M3b/T0: scripted instruments and controls through the engine. A scripted Beast Sampler
//! instrument (the Rust test engine from `ph_sampler::script::testing`: a harmony note a
//! fixed interval up after a delay, at a seeded random velocity, from a timer) renders
//! bit-identically live and offline across block and buffer sizes, a mid-song note edit, a
//! mid-song instrument edit (a new script instance), a stop and a restart; a callback that
//! overruns its budget is dropped identically live and offline; a starved script on the real
//! device's policy never makes the audio thread wait; and an instrument control bound to a
//! group's gain moves the sound from its value, automation and a controller lane.

use super::*;
use crate::script::Lead;
use ph_sampler::script::link::{ScriptLog, ScriptPolicy, ScriptThread, link};
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

/// The harmony script: a fifth up (+7), 100 frames after each note.
const HARMONY: &str = "interval=7 delay=100";

/// One tone instrument (`gen:tone`, root 69) on channel 0, a melody over 4 bars, `script`
/// as its Luau text (run by the test engine), and `controls` added to it.
pub(super) fn scripted_song(script: Option<&str>) -> Project {
    scripted_song_with(script, |_| {})
}

/// [`scripted_song`] with its one group changed by `group` first.
pub(super) fn scripted_song_with(script: Option<&str>, group: impl FnOnce(&mut Group)) -> Project {
    let mut e = Edit::new(&Project::empty("scripted"));
    let i = e.add_instrument(HausInstrument::new("Lead")).unwrap();
    let mut g = Group::new("tone");
    g.amp_env.release = 0.05;
    group(&mut g);
    let g = e.add_group(i, g).unwrap();
    e.add_zone(
        i,
        Zone::new(g, SampleRef::File("gen:tone".into()), KeyRange::ALL, 69),
    )
    .unwrap();
    if let Some(s) = script {
        e.set_script(i, Some(InstrumentScript::new(ScriptLanguage::Luau, s)))
            .unwrap();
    }
    let ch = e
        .add_channel(
            "Lead",
            InstrumentSpec::MultiSampler {
                library: None,
                instrument: Some(i),
                params: Default::default(),
            },
        )
        .unwrap();
    let pat = e.add_pattern("Melody").unwrap();
    for s in 0..16u64 {
        let mut n = NoteSpec::new(57 + (s * 5 % 12) as u8, s * STEP, STEP + STEP / 2);
        n.velocity = 0.5 + (s % 3) as f32 * 0.2;
        e.add_note(pat, ch, n).unwrap();
    }
    for bar in 0..4 {
        e.add_clip(0, pat, bar * 4 * PPQ).unwrap();
    }
    e.finish().0
}

/// A note edit (the node is kept) and an instrument edit (the node, and so the script
/// instance, is rebuilt).
pub(super) fn note_edit(p: &Project) -> Project {
    let mut e = Edit::new(p);
    let pat = *p.patterns.keys().next().unwrap();
    e.add_note(pat, ChannelId(0), NoteSpec::new(76, 7 * STEP, STEP))
        .unwrap();
    e.finish().0
}

pub(super) fn instrument_edit(p: &Project) -> Project {
    let mut e = Edit::new(p);
    e.update_zone(InstrumentId(0), ZoneId(0), |z| z.volume_db = -2.0)
        .unwrap();
    e.finish().0
}

/// `run_sim`, also returning the engine's script underruns.
pub(super) fn run_sim_counted(
    initial: &Project,
    script: &[(usize, Act)],
    frames: usize,
    buffer: u32,
    pull: usize,
    threads: usize,
) -> ([Vec<f32>; 2], u64, Vec<crate::ScriptInstance>) {
    let (engine, mut dev) = sim(buffer, threads);
    engine.set_project(Arc::new(initial.clone())).unwrap();
    let mut out = [vec![0.0f32; frames], vec![0.0f32; frames]];
    let mut k = 0;
    let mut at = 0;
    while at < frames {
        while k < script.len() && script[k].0 <= at {
            assert_eq!(script[k].0 % pull, 0, "action off the pull grid");
            match &script[k].1 {
                Act::T(t) => {
                    engine.transport(t.clone());
                }
                Act::P(p) => engine.set_project(p.clone()).unwrap(),
                Act::Preview(c, key, v, on) => engine.preview_note(*c, *key, *v, *on),
            }
            k += 1;
        }
        let n = pull.min(frames - at);
        let [l, r] = &mut out;
        dev.pull_into(&mut l[at..at + n], &mut r[at..at + n]);
        at += n;
    }
    let st = engine.stats();
    (out, st.script_underruns, engine.script_instances())
}

pub(super) fn check_live_matches_offline(
    p: &Project,
    script: &[(usize, Act)],
    frames: usize,
) -> [Vec<f32>; 2] {
    let reference = run_offline(p, script, frames, 256, 1);
    for (block, workers) in [(64, 1), (1000, 2)] {
        let off = run_offline(p, script, frames, block, workers);
        assert_bits_eq(&reference, &off, &format!("offline block {block}"));
    }
    for (buffer, pull, threads) in [(256, 256, 1), (128, 512, 2)] {
        let (live, underruns, inst) = run_sim_counted(p, script, frames, buffer, pull, threads);
        assert_bits_eq(
            &reference,
            &live,
            &format!("live buffer {buffer} pull {pull}"),
        );
        assert_eq!(
            underruns, 0,
            "the simulated device waits: no script underruns"
        );
        assert_eq!(inst.len(), 1, "{inst:?}");
    }
    reference
}

#[test]
fn a_scripted_instrument_renders_live_exactly_as_offline() {
    let p = scripted_song(Some(HARMONY));
    let frames = 4 * 2 * SR as usize;
    let script = vec![
        (0, Act::T(TransportCommand::Play)),
        (48_128, Act::P(Arc::new(note_edit(&p)))),
        (
            2 * 48_128,
            Act::P(Arc::new(instrument_edit(&note_edit(&p)))),
        ),
        (5 * 48_128, Act::T(TransportCommand::Stop)),
        (5 * 48_128 + 2048, Act::T(TransportCommand::Play)),
    ];
    let scripted = check_live_matches_offline(&p, &script, frames);
    assert!(peak(&scripted[0]) > 0.05, "it sounds");
    // the harmony is heard: the same song without the script differs
    let plain = run_offline(
        &scripted_song(None),
        &script_without_edits(),
        frames,
        256,
        1,
    );
    let differs = scripted[0]
        .iter()
        .zip(&plain[0])
        .take(48_128)
        .any(|(a, b)| a.to_bits() != b.to_bits());
    assert!(differs, "the script added notes");
}

pub(super) fn script_without_edits() -> Vec<(usize, Act)> {
    vec![(0, Act::T(TransportCommand::Play))]
}

#[test]
fn an_unscripted_note_path_is_untouched_by_a_failed_script() {
    // a script the engine cannot make (not test-engine text): the instrument plays as if it
    // had none, bit for bit, and the log says why
    let frames = SR as usize * 2;
    let play = script_without_edits();
    // (a syntax error: not test-engine text, and with the `luau` feature not Luau either)
    let bad = scripted_song(Some("function on_note(e)"));
    let plain = scripted_song(None);
    let a = run_offline(&bad, &play, frames, 256, 1);
    let b = run_offline(&plain, &play, frames, 256, 1);
    assert_bits_eq(&a, &b, "a script that cannot run plays unscripted");
    let (_, _, inst) = run_sim_counted(&bad, &play, 4096, 256, 256, 1);
    assert_eq!(inst.len(), 1);
    assert!(!inst[0].running);
    assert!(
        inst[0]
            .lines
            .iter()
            .any(|l| l.message.contains("cannot run") || l.message.contains("stopped")),
        "{:?}",
        inst[0].lines
    );
}

#[test]
fn an_overrun_is_dropped_identically_live_and_offline() {
    // every note on key 60 (some of the melody) burns past the budget: its harmony is
    // dropped and the note itself plays unscripted, the same way in every render
    let p = scripted_song(Some("interval=7 delay=100 burn=60"));
    let frames = 3 * SR as usize;
    let play = vec![
        (0, Act::T(TransportCommand::Play)),
        (2 * 48_128, Act::T(TransportCommand::Stop)),
        (2 * 48_128 + 1024, Act::T(TransportCommand::Play)),
    ];
    let over = check_live_matches_offline(&p, &play, frames);
    let fine = run_offline(&scripted_song(Some(HARMONY)), &play, frames, 256, 1);
    assert!(
        over[0]
            .iter()
            .zip(&fine[0])
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "the overrun callbacks' harmonies are gone"
    );
    let (_, _, inst) = run_sim_counted(&p, &play, frames, 256, 256, 1);
    assert!(
        inst[0].lines.iter().any(|l| l.message.contains("budget")),
        "{:?}",
        inst[0].lines
    );
}

/// The real device's policy with the script thread stopped: the sampler never waits, plays
/// the block's notes unscripted, and counts script underruns.
#[test]
fn a_starved_script_never_makes_the_audio_thread_wait() {
    let p = scripted_song(Some(HARMONY));
    let spec = p.channels[&ChannelId(0)].instrument.clone();
    let mut audio = crate::player::AudioCtx::new(crate::stream::StreamPolicy::Live);
    let (mut node, _, lead) =
        crate::plan::create_instrument(&p, &spec, &GenAssets, Some(&mut audio)).unwrap();
    let mut lead: Box<Lead> = lead.expect("a scripted instrument has a lead");
    audio.script.thread.set_paused(true);
    node.activate(&ph_node::ActivateInfo {
        sample_rate: SR as f64,
        max_frames: 256,
        quality: Quality::Live,
        seed: 1,
    });
    let stream = vec![crate::plan::NoteEv {
        start: 100,
        end: 20_000,
        key: 69,
        velocity: 0.8,
        pan: 0.0,
        fine_pitch: 0.0,
    }];
    let mut l = vec![0.0f32; 256];
    let mut r = vec![0.0f32; 256];
    let mut out = Vec::new();
    let t0 = std::time::Instant::now();
    for b in 0..20u64 {
        lead.chunk(&stream, b as i64 * 256, 256, true, b == 0, None, None);
        let ctx = ph_node::ProcessContext {
            sample_rate: SR as f64,
            frames: 256,
            song_pos_samples: b as i64 * 256,
            song_pos_ticks: 0.0,
            bpm: 120.0,
            playing: true,
            live: true,
        };
        assert_no_alloc::assert_no_alloc(|| {
            let mut chans: [&mut [f32]; 2] = [&mut l, &mut r];
            let mut ports: [&mut [&mut [f32]]; 1] = [&mut chans];
            let mut io = ph_node::ProcessIo {
                inputs: &[],
                outputs: &mut ports,
                events: &[],
            };
            node.process(&ctx, &mut io);
        });
        out.extend_from_slice(&l);
    }
    assert!(
        t0.elapsed() < std::time::Duration::from_millis(400),
        "the audio thread waited for the script"
    );
    assert!(peak(&out) > 0.05, "the note plays, unscripted");
    assert!(
        audio.script.underruns.load(Relaxed) >= 20,
        "every block counted: {}",
        audio.script.underruns.load(Relaxed)
    );
    audio.script.thread.set_paused(false);
}

/// The link on its own under the real device's policy: the same check without the sampler.
#[test]
fn a_starved_link_counts_underruns() {
    let thread = ScriptThread::new();
    thread.set_paused(true);
    let under = Arc::new(AtomicU64::new(0));
    let (mut port, feed) = link(&thread, ScriptPolicy::Live, under.clone(), ScriptLog::new());
    let mut lead = Lead::new(feed, ScriptLog::new());
    let stream = vec![crate::plan::NoteEv {
        start: 10,
        end: 100,
        key: 60,
        velocity: 1.0,
        pan: 0.0,
        fine_pitch: 0.0,
    }];
    lead.chunk(&stream, 0, 256, true, true, None, None);
    port.begin();
    port.end_inputs(256);
    let mut out = Vec::with_capacity(16);
    port.take(0, 256, &mut out);
    assert_eq!(under.load(Relaxed), 1);
    assert_eq!(out.len(), 2, "the note's on and off, unscripted: {out:?}");
}

// ------------------------------------------------------------------------------ controls

/// The tone instrument with a `Level` knob bound to its group's gain (0..1), at `value`,
/// learned to CC 11.
pub(super) fn controlled(value: f32) -> Project {
    let p = scripted_song(None);
    let mut e = Edit::new(&p);
    let mut c = Control::new("Level", ControlKind::Knob, 0.0, 1.0);
    c.value = value;
    c.default = 1.0;
    c.cc = Some(11);
    c.bindings.push(ControlBinding::new(
        BindingTarget::Group {
            group: GroupId(0),
            param: BindParam::Gain,
        },
        0.0,
        1.0,
    ));
    e.add_control(InstrumentId(0), c).unwrap();
    e.finish().0
}

#[test]
fn a_control_bound_to_group_gain_scales_the_group() {
    let frames = SR as usize;
    let play = script_without_edits();
    let full = run_offline(&controlled(1.0), &play, frames, 256, 1);
    let half = run_offline(&controlled(0.5), &play, frames, 256, 1);
    let none = run_offline(&scripted_song(None), &play, frames, 256, 1);
    assert_bits_eq(&full, &none, "a control at full gain changes nothing");
    let (pf, ph) = (peak(&full[0]), peak(&half[0]));
    assert!((ph / pf - 0.5).abs() < 1e-3, "half the gain: {ph} / {pf}");
    // moving the control mid-song keeps the node (a parameter, not a rebuild) and live
    // matches offline
    let p = controlled(1.0);
    let mut e = Edit::new(&p);
    e.set_control_value(InstrumentId(0), ControlId(0), 0.25)
        .unwrap();
    let moved = e.finish().0;
    let script = vec![
        (0, Act::T(TransportCommand::Play)),
        (48_128 / 2, Act::P(Arc::new(moved))),
    ];
    let reference = run_offline(&p, &script, frames, 256, 1);
    let live = run_sim(&p, &script, frames, 256, 256, 1);
    assert_bits_eq(&reference, &live, "a control move live and offline");
    let late = peak(&reference[0][36_000..frames]);
    assert!(late < 0.3 * pf, "quieter after the move: {late} vs {pf}");
}

#[test]
fn automation_and_a_controller_lane_drive_a_control() {
    let frames = SR as usize;
    let play = script_without_edits();
    let full = run_offline(&controlled(1.0), &play, frames, 256, 1);
    let pf = peak(&full[0][..frames / 2]);
    // automation of ctl.0: held at 0.5 from the start
    let mut e = Edit::new(&controlled(1.0));
    let clip = e
        .add_automation_clip(
            1,
            0,
            8 * PPQ,
            ParamPath::ChannelParam(ChannelId(0), "ctl.0".into()),
        )
        .unwrap();
    e.add_point(clip, 0, 0.5, CurveKind::Hold, 0.0).unwrap();
    let automated = run_offline(&e.finish().0, &play, frames, 256, 1);
    let pa = peak(&automated[0][..frames / 2]);
    assert!(
        (pa / pf - 0.5).abs() < 1e-3,
        "automation halves it: {pa} / {pf}"
    );
    // a CC 11 lane at 0.25 in the pattern moves the learned control
    let mut e = Edit::new(&controlled(1.0));
    let pat = *e.project().patterns.keys().next().unwrap();
    e.add_cc_point(
        pat,
        ChannelId(0),
        CcPointSpec {
            controller: Controller::Cc(11),
            tick: 0,
            value: 0.25,
            curve: CurveKind::Hold,
            tension: 0.0,
        },
    )
    .unwrap();
    let laned = run_offline(&e.finish().0, &play, frames, 256, 1);
    let pl = peak(&laned[0][..frames / 2]);
    assert!(
        // lanes reach the instrument as 7-bit MIDI values: 0.25 is 32/127
        (pl / pf - 32.0 / 127.0).abs() < 1e-3,
        "the lane sets a quarter: {pl} / {pf}"
    );
}

// ------------------------------------------------------------------ loops, jumps, mutes

/// Loops wrap where the transport does, with a note held across the wrap, in song mode
/// (a loop region ending mid-note), across a mute and unmute (the sampler keeps running), and
/// when the loop region moves under the lead while it plays (the channel is cut and restarts
/// like a seek): live matches offline in every case, with no underruns.
#[test]
fn scripted_loops_mutes_and_loop_moves_match_live_and_offline() {
    let p = scripted_song(Some(HARMONY));
    let frames = 4 * SR as usize;
    let muted = {
        let mut e = Edit::new(&p);
        e.update_channel(ChannelId(0), |c| c.muted = true).unwrap();
        e.finish().0
    };
    let script = vec![
        // a 1-bar-and-a-step loop: the wrap lands inside a held note
        (
            0,
            Act::T(TransportCommand::SetLoop(Some((0, 4 * PPQ + STEP)))),
        ),
        (0, Act::T(TransportCommand::Play)),
        (48_128, Act::P(Arc::new(muted))),
        (48_128 + 8192, Act::P(Arc::new(p.clone()))),
        // the transport is past 2 beats: the new loop sends it back while the lead is ahead
        (
            2 * 48_128,
            Act::T(TransportCommand::SetLoop(Some((PPQ, 2 * PPQ)))),
        ),
        (3 * 48_128, Act::T(TransportCommand::SetLoop(None))),
    ];
    let out = check_live_matches_offline(&p, &script, frames);
    assert!(
        peak(&out[0][2 * 48_128 + 4096..3 * 48_128]) > 0.05,
        "it plays after the jump"
    );
}

#[test]
fn a_scripted_pattern_loop_matches_live_and_offline() {
    let p = scripted_song(Some(HARMONY));
    let pat = *p.patterns.keys().next().unwrap();
    let frames = 5 * SR as usize;
    let script = vec![
        (
            0,
            Act::T(TransportCommand::SetMode(crate::PlayMode::Pattern(pat))),
        ),
        (0, Act::T(TransportCommand::Play)),
    ];
    let out = check_live_matches_offline(&p, &script, frames);
    assert!(
        peak(&out[0][3 * SR as usize..]) > 0.05,
        "the pattern keeps looping"
    );
}

/// Live input to a scripted channel takes the one-block path: it is heard one block
/// (`max_frames`) later than on an unscripted one, and is scripted too (its harmony
/// follows). The sequenced notes around it are unchanged.
#[test]
fn preview_notes_on_a_scripted_channel_are_one_block_late() {
    let frames = SR as usize;
    let at = 12_288;
    let first_change = |p: &Project| -> (usize, u32) {
        let base = vec![(0, Act::T(TransportCommand::Play))];
        let mut with = base.clone();
        with.push((at, Act::Preview(ChannelId(0), 90, 0.9, true)));
        with.push((at + 9_216, Act::Preview(ChannelId(0), 90, 0.9, false)));
        let plain = run_sim(p, &base, frames, 256, 256, 1);
        let (engine, _) = sim(256, 1);
        engine.set_project(Arc::new(p.clone())).unwrap();
        let latency = engine.script_latency_frames();
        let (pre, _, _) = run_sim_counted(p, &with, frames, 256, 256, 1);
        let k = (0..frames)
            .find(|&i| pre[0][i].to_bits() != plain[0][i].to_bits())
            .expect("the preview sounds");
        (k, latency)
    };
    let (unscripted, _) = first_change(&scripted_song(None));
    let (scripted, latency) = first_change(&scripted_song(Some(HARMONY)));
    // (a tone starting at phase 0 differs from the frame after its start)
    assert!(
        (at..at + 2).contains(&unscripted),
        "an unscripted channel plays it at once: {unscripted}"
    );
    assert_eq!(
        scripted,
        unscripted + latency as usize,
        "a scripted one plays it one block ({latency} frames) later"
    );
}

/// Cuts of scripted channels (`Runtime::lead_jumps`) in an offline run of `script`.
fn lead_jumps(initial: &Project, script: &[(usize, Act)], frames: usize) -> u64 {
    let a = GenAssets;
    let mut off = crate::offline::Offline::new(initial, settings(256), &a, 0).unwrap();
    let (mut at, mut k) = (0, 0);
    while at < frames {
        while k < script.len() && script[k].0 <= at {
            match &script[k].1 {
                Act::T(t) => off.transport(t.clone()),
                Act::P(p) => off.set_project(p, &a).unwrap(),
                Act::Preview(..) => {}
            }
            k += 1;
        }
        let next = script.get(k).map_or(frames, |s| s.0.min(frames));
        off.render(next - at, 256);
        at = next;
    }
    off.rt.lead_jumps
}

/// The lead's jump check: never at a regular loop wrap or a song end, once when the loop
/// region moves under it.
#[test]
fn a_scripted_channel_is_cut_only_when_the_transport_jumps() {
    let p = scripted_song(Some(HARMONY));
    let pat = *p.patterns.keys().next().unwrap();
    let frames = 4 * SR as usize;
    let looped = vec![
        (
            0,
            Act::T(TransportCommand::SetLoop(Some((0, 4 * PPQ + STEP)))),
        ),
        (0, Act::T(TransportCommand::Play)),
    ];
    assert_eq!(lead_jumps(&p, &looped, frames), 0, "song loop wraps");
    let pattern = vec![
        (
            0,
            Act::T(TransportCommand::SetMode(crate::PlayMode::Pattern(pat))),
        ),
        (0, Act::T(TransportCommand::Play)),
    ];
    assert_eq!(lead_jumps(&p, &pattern, frames), 0, "pattern wraps");
    let plain = vec![(0, Act::T(TransportCommand::Play))];
    assert_eq!(
        lead_jumps(&p, &plain, 10 * SR as usize),
        0,
        "past the song end"
    );
    let moved = vec![
        (0, Act::T(TransportCommand::Play)),
        (
            2 * 48_128,
            Act::T(TransportCommand::SetLoop(Some((PPQ, 2 * PPQ)))),
        ),
    ];
    assert_eq!(
        lead_jumps(&p, &moved, frames),
        1,
        "the loop moved under the lead"
    );
}
