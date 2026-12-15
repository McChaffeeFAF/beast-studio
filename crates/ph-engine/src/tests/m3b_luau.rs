//! M3b/T3: T0's determinism proofs again, with real Luau scripts in place of the Rust test
//! engine (built with the `luau` feature, which `ph-control` switches on, so a `--workspace`
//! test run has it; `cargo test -p ph-engine` alone skips this module). A Luau script with
//! seeded randomness, `wait` timers, `set_timer` and notes with durations renders
//! bit-identically live and offline across block and buffer sizes, a mid-song note edit and
//! instrument edit, loops and a stop and restart; a budget overrun is dropped identically; a
//! runaway loop and a runaway allocation are stopped without stopping playback; a starved
//! Luau script never makes the audio thread wait; and an offline render whose script does not
//! answer is an error.

use super::m3b_scripts::{
    check_live_matches_offline, instrument_edit, note_edit, run_sim_counted, script_without_edits,
    scripted_song, scripted_song_with,
};
use super::*;
use std::sync::atomic::Ordering::Relaxed;

/// A harmony a fifth up after 100 frames (a `wait`), at a seeded velocity, released with its
/// note; every fourth note also sets a timer that plays an octave echo with a duration.
pub(super) const HARMONY_LUAU: &str = r#"
-- a fifth up after 100 frames, released with the note
local count = 0
local echoes = {}

function on_note(e)
  count += 1
  local velocity = e.velocity * (0.5 + 0.5 * math.random())
  if count % 4 == 0 then
    echoes[count] = e.key
    set_timer(ms(50), count)
  end
  wait(100)
  play_note(e.key + 7, velocity, nil, e.id)
end

function on_timer(token)
  local key = echoes[token]
  echoes[token] = nil
  if key then
    play_note(key + 12, 0.3, ms(40))
  end
end
"#;

#[test]
fn a_luau_script_renders_live_exactly_as_offline() {
    let p = scripted_song(Some(HARMONY_LUAU));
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
    let (_, _, inst) = run_sim_counted(&p, &script_without_edits(), 4096, 256, 256, 1);
    assert!(inst[0].running, "{:?}", inst[0].lines);
    assert!(
        inst[0].lines.iter().all(|l| l.level != "error"),
        "{:?}",
        inst[0].lines
    );
}

#[test]
fn a_luau_script_loops_and_wraps_identically() {
    let p = scripted_song(Some(HARMONY_LUAU));
    let frames = 4 * SR as usize;
    let script = vec![
        (
            0,
            Act::T(TransportCommand::SetLoop(Some((0, 4 * PPQ + STEP)))),
        ),
        (0, Act::T(TransportCommand::Play)),
        (
            2 * 48_128,
            Act::T(TransportCommand::SetLoop(Some((PPQ, 2 * PPQ)))),
        ),
        (3 * 48_128, Act::T(TransportCommand::SetLoop(None))),
    ];
    let out = check_live_matches_offline(&p, &script, frames);
    assert!(
        peak(&out[0][3 * 48_128..]) > 0.05,
        "it plays after the jumps"
    );
}

/// Notes on key 60 burn their budget; the overrun is dropped the same way in every render
/// and the rest of the script keeps working.
#[test]
fn a_luau_budget_overrun_is_dropped_identically_live_and_offline() {
    let src = format!(
        "{HARMONY_LUAU}\nlocal inner = on_note\nfunction on_note(e)\n  if e.key == 60 then\n    while true do end\n  end\n  inner(e)\nend\n"
    );
    let p = scripted_song(Some(&src));
    let frames = 3 * SR as usize;
    let play = vec![
        (0, Act::T(TransportCommand::Play)),
        (2 * 48_128, Act::T(TransportCommand::Stop)),
        (2 * 48_128 + 1024, Act::T(TransportCommand::Play)),
    ];
    let over = check_live_matches_offline(&p, &play, frames);
    let fine = run_offline(&scripted_song(Some(HARMONY_LUAU)), &play, frames, 256, 1);
    assert!(
        over[0]
            .iter()
            .zip(&fine[0])
            .any(|(a, b)| a.to_bits() != b.to_bits()),
        "the overrun callbacks' harmonies are gone"
    );
    let (_, _, inst) = run_sim_counted(&p, &play, frames, 256, 256, 1);
    assert!(inst[0].running, "an overrun stops one callback only");
    assert!(
        inst[0].lines.iter().any(|l| l.message.contains("budget")),
        "{:?}",
        inst[0].lines
    );
}

/// A runaway allocation stops the script for good; the instrument goes on playing,
/// unscripted, and the log says why.
#[test]
fn a_runaway_allocation_stops_the_script_not_the_playback() {
    let src = "local hoard = {}\nfunction on_note(e)\n  play_note(e.key + 7, 0.5, nil, e.id)\n  if e.key == 60 then\n    for i = 1, 1e9 do hoard[i] = { i } end\n  end\nend\n";
    let p = scripted_song(Some(src));
    let frames = 2 * SR as usize;
    let play = script_without_edits();
    let out = check_live_matches_offline(&p, &play, frames);
    let tail = SR as usize..frames;
    assert!(peak(&out[0][tail.clone()]) > 0.05, "playback goes on");
    let (_, _, inst) = run_sim_counted(&p, &play, frames, 256, 256, 1);
    assert!(!inst[0].running, "stopped for good: {:?}", inst[0].lines);
    assert!(
        inst[0]
            .lines
            .iter()
            .any(|l| l.message.contains("memory cap")),
        "{:?}",
        inst[0].lines
    );
}

/// The real device's policy with the script thread stopped: the audio thread never waits for
/// a Luau script; the block plays unscripted and counts.
#[test]
fn a_starved_luau_script_never_makes_the_audio_thread_wait() {
    let p = scripted_song(Some(HARMONY_LUAU));
    let spec = p.channels[&ChannelId(0)].instrument.clone();
    let mut audio = crate::player::AudioCtx::new(crate::stream::StreamPolicy::Live);
    let (mut node, _, lead) =
        crate::plan::create_instrument(&p, &spec, &GenAssets, Some(&mut audio)).unwrap();
    let mut lead = lead.expect("a scripted instrument has a lead");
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
    assert!(audio.script.underruns.load(Relaxed) >= 20);
    audio.script.thread.set_paused(false);
}

/// Offline, a block whose script does not answer in time is a render error, not a silent
/// underrun (T0 left it as an underrun).
#[test]
fn an_offline_script_timeout_is_a_render_error() {
    let p = scripted_song(Some(HARMONY_LUAU));
    let mut off = crate::offline::Offline::new(&p, settings(256), &GenAssets, 0).unwrap();
    // a fresh instance (the instrument edit rebuilds the node) under a short limit, with the
    // script thread stopped
    off.script_ctx().wait_limit = Some(std::time::Duration::from_millis(30));
    off.script_ctx().thread.set_paused(true);
    off.set_project(&instrument_edit(&p), &GenAssets).unwrap();
    off.transport(TransportCommand::Play);
    off.render(2048, 256);
    let err = off.script_check().unwrap_err();
    assert!(
        matches!(&err, crate::EngineError::Script(m) if m.contains("did not answer")),
        "{err}"
    );
    off.script_ctx().thread.set_paused(false);
    // and a render that keeps up is fine
    let mut ok = crate::offline::Offline::new(&p, settings(256), &GenAssets, 0).unwrap();
    ok.transport(TransportCommand::Play);
    ok.render(4096, 256);
    ok.script_check().unwrap();
    let rendered = crate::render_offline(
        &p,
        &crate::RenderSettings {
            mode: crate::PlayMode::Song,
            range: None,
            sample_rate: SR,
            quality: Quality::Live,
            include_tail: false,
            block_frames: 256,
        },
        &GenAssets,
    );
    assert!(rendered.is_ok());
}

// ------------------------------------------------------------- controllers, controls, actions

/// The melody with a CC 1 lane ramping 0 → 1 over its pattern (so over every bar).
fn with_lane(p: &Project) -> Project {
    let mut e = Edit::new(p);
    let pat = *e.project().patterns.keys().next().unwrap();
    for (tick, value, curve) in [
        (0, 0.0, CurveKind::Linear),
        (4 * PPQ - 1, 1.0, CurveKind::Hold),
    ] {
        e.add_cc_point(
            pat,
            ChannelId(0),
            CcPointSpec {
                controller: Controller::Cc(1),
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

/// Controller lanes reach the script's `on_controller` ahead, through the lead, so a script
/// that plays from them renders identically live and offline, across loops.
#[test]
fn controller_lanes_reach_the_script_identically_live_and_offline() {
    let src = r#"
local level = 0
local seen = 0
function on_controller(c, v)
  if c == 1 then
    level = v
    seen += 1
    if seen % 50 == 1 then log("cc", c, v, now()) end
  end
end
function on_note(e)
  play_note(e.key + 12, 0.1 + 0.8 * level, nil, e.id)
  change_tune(e.id, level * 0.5)
end
"#;
    let p = with_lane(&scripted_song(Some(src)));
    let frames = 3 * SR as usize;
    let script = vec![
        (
            0,
            Act::T(TransportCommand::SetLoop(Some((0, 4 * PPQ + STEP)))),
        ),
        (0, Act::T(TransportCommand::Play)),
        (48_128, Act::T(TransportCommand::SetLoop(None))),
    ];
    let out = check_live_matches_offline(&p, &script, frames);
    let plain = run_offline(&with_lane(&scripted_song(None)), &script, frames, 256, 1);
    assert!(
        out[0]
            .iter()
            .zip(&plain[0])
            .any(|(a, b)| a.to_bits() != b.to_bits())
    );
    let (_, _, inst) = run_sim_counted(&p, &script, frames, 256, 256, 1);
    let cc: Vec<&crate::ScriptLine> = inst[0]
        .lines
        .iter()
        .filter(|l| l.message.starts_with("cc 1"))
        .collect();
    assert!(cc.len() >= 2, "{:?}", inst[0].lines);
}

/// Per-note tune, volume and pan, group and zone parameters: each changes the sound as
/// `docs/formats/script-host.md` §3 says.
#[test]
fn script_actions_change_the_sound() {
    let frames = SR as usize;
    let play = script_without_edits();
    let render = |src: Option<&str>| run_offline(&scripted_song(src), &play, frames, 256, 1);
    let plain = render(None);
    let pk = |x: &[Vec<f32>; 2]| peak(&x[0][..frames / 2]);
    let ratio = |src: &str| pk(&render(Some(src))) / pk(&plain);
    // -6 dB on each note, from its own callback and from a later timer
    assert!((ratio("function on_note(e) change_volume(e.id, -6.0206) end") - 0.5).abs() < 0.01);
    // from a timer one frame later: the note's first control period is still loud
    let rms = |x: &[Vec<f32>; 2]| x[0].iter().map(|v| v * v).sum::<f32>().sqrt();
    let late = rms(&render(Some(
        "function on_note(e) wait(1) change_volume(e.id, -6.0206) end",
    ))) / rms(&plain);
    assert!(late > 0.5 && late < 0.6, "{late}");
    // a group's and a zone's gain
    assert!((ratio("function on_init() set_group_param(0, 'gain', 0.5) end") - 0.5).abs() < 0.01);
    assert!(
        (ratio("function on_init() set_zone_param(0, 'volume', -6.0206) end") - 0.5).abs() < 0.01
    );
    // hard left: the right channel goes quiet
    let left = render(Some("function on_note(e) change_pan(e.id, -1) end"));
    assert!(peak(&left[1][..frames / 2]) < 1e-4, "{}", peak(&left[1]));
    // a glide: the tune moves in steps from timers; live equals offline
    let glide = "function on_note(e)\n  for i = 1, 8 do\n    wait(ms(5))\n    change_tune(e.id, 0.25, true)\n  end\nend";
    let p = scripted_song(Some(glide));
    let g = check_live_matches_offline(&p, &play, frames);
    assert!(
        g[0].iter()
            .zip(&plain[0])
            .any(|(a, b)| a.to_bits() != b.to_bits())
    );
}

/// A group's `cutoff`, `resonance`, `attack` and `release` from a script (M3b/T3, on T2's
/// parameter targets): the filter follows sounding notes, the envelope stages apply to the
/// next notes; on a group without a filter the filter params change nothing; live equals
/// offline.
#[test]
fn script_filter_and_envelope_params_change_the_sound() {
    let frames = SR as usize;
    let play = script_without_edits();
    let filtered = |g: &mut Group| {
        g.filter = Some(Filter {
            kind: FilterKind::LowPass12,
            cutoff: 8000.0,
            resonance: 0.0,
            key_track: 0.0,
            env_depth: 0.0,
        })
    };
    let render = |p: &Project| run_offline(p, &play, frames, 256, 1);
    let rms = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>().sqrt();
    let same = |a: &[Vec<f32>; 2], b: &[Vec<f32>; 2]| {
        a[0].iter()
            .zip(&b[0])
            .all(|(x, y)| x.to_bits() == y.to_bits())
    };
    // cutoff on a group without a filter: nothing
    let plain = render(&scripted_song(None));
    let no_filter = render(&scripted_song(Some(
        "function on_init() set_group_param(0, 'cutoff', 200) end",
    )));
    assert!(same(&plain, &no_filter));
    // a low cutoff darkens (quieter for a tone well above it), resonance changes it again
    let open = render(&scripted_song_with(None, filtered));
    let dark_src = "function on_init() set_group_param(0, 'cutoff', 100) end";
    let dark = render(&scripted_song_with(Some(dark_src), filtered));
    assert!(
        rms(&dark[0]) < 0.5 * rms(&open[0]),
        "{} {}",
        rms(&dark[0]),
        rms(&open[0])
    );
    let res = render(&scripted_song_with(
        Some(
            "function on_init() set_group_param(0, 'cutoff', 100) set_group_param(0, 'resonance', 24) end",
        ),
        filtered,
    ));
    assert!(!same(&dark, &res));
    // from a note callback: the sounding note follows
    let late = render(&scripted_song_with(
        Some("function on_note(e) wait(ms(20)) set_group_param(0, 'cutoff', 100) end"),
        filtered,
    ));
    assert!(rms(&late[0]) < rms(&open[0]) && rms(&late[0]) > rms(&dark[0]));
    // a slow attack: the first 10 ms are much quieter
    let head = |x: &[Vec<f32>; 2]| rms(&x[0][..480]);
    let slow = render(&scripted_song(Some(
        "function on_init() set_group_param(0, 'attack', 0.5) end",
    )));
    assert!(
        head(&slow) < 0.2 * head(&plain),
        "{} {}",
        head(&slow),
        head(&plain)
    );
    // a long release: each note rings on under the next, so the render is louder
    let long = render(&scripted_song(Some(
        "function on_init() set_group_param(0, 'release', 1.0) end",
    )));
    assert!(rms(&long[0]) > rms(&plain[0]));
    // live equals offline
    check_live_matches_offline(&scripted_song_with(Some(dark_src), filtered), &play, frames);
}

/// A control moved by a project edit (its parameter) reaches `on_control`; the script's own
/// `set_control` moves the control (and its group gain) without calling back.
#[test]
fn controls_reach_the_script_and_the_script_moves_controls() {
    let with = |p: &Project, src: &str| {
        let mut e = Edit::new(p);
        e.set_script(
            InstrumentId(0),
            Some(InstrumentScript::new(ScriptLanguage::Luau, src)),
        )
        .unwrap();
        e.finish().0
    };
    let src = "function on_control(c, v) log('control', c, v) end";
    let p = with(&super::m3b_scripts::controlled(1.0), src);
    let mut e = Edit::new(&p);
    e.set_control_value(InstrumentId(0), ControlId(0), 0.25)
        .unwrap();
    let moved = e.finish().0;
    let script = vec![
        (0, Act::T(TransportCommand::Play)),
        (12_288, Act::P(Arc::new(moved))),
    ];
    let (_, _, inst) = run_sim_counted(&p, &script, 24_576, 256, 256, 1);
    assert!(
        inst[0].lines.iter().any(|l| l.message == "control 0 0.25"),
        "{:?}",
        inst[0].lines
    );
    // the script halves the control bound to the group's gain: half as loud, and no echo
    let src = "function on_init() set_control(0, 0.5) end\nfunction on_control(c, v) log('echo', c, v) end";
    let half = with(&super::m3b_scripts::controlled(1.0), src);
    let frames = SR as usize;
    let play = script_without_edits();
    let full = run_offline(&super::m3b_scripts::controlled(1.0), &play, frames, 256, 1);
    let h = run_offline(&half, &play, frames, 256, 1);
    let r = peak(&h[0][..frames / 2]) / peak(&full[0][..frames / 2]);
    assert!((r - 0.5).abs() < 0.01, "{r}");
    let (_, _, inst) = run_sim_counted(&half, &play, 4096, 256, 256, 1);
    assert!(
        !inst[0].lines.iter().any(|l| l.message.starts_with("echo")),
        "{:?}",
        inst[0].lines
    );
}

/// A play after a stop starts the script afresh (M3b/T3: the Luau engine is new at every
/// reset and init runs again): its variables do not carry over, so the second pass equals the
/// first bit for bit, live, even with a key held at the stop and a `wait` suspended.
#[test]
fn a_play_after_a_stop_starts_the_script_afresh() {
    let src = r#"
local n = 0
function on_init() log("init") end
function on_note(e)
  n += 1
  change_volume(e.id, -1.5 * n)   -- any carried state changes the sound
  if n == 3 then
    -- what the script leaves in the sampler must not outlive the stop either
    set_group_param(0, "volume", -6)
    set_control(0, 0.5)
  end
  wait(ms(30))
  play_note(e.key + 7, 0.2 + 0.05 * n, nil, e.id)
end
"#;
    // with a control bound to the group's gain, which the script moves
    let mut e = Edit::new(&super::m3b_scripts::controlled(1.0));
    e.set_script(
        InstrumentId(0),
        Some(InstrumentScript::new(ScriptLanguage::Luau, src)),
    )
    .unwrap();
    let p = e.finish().0;
    // the second play starts at 96 000; the stop at 29 952 is mid-note and mid-wait
    let (gap, len) = (96_000usize, 29_952usize);
    let script = vec![
        (0, Act::T(TransportCommand::Play)),
        (len, Act::T(TransportCommand::Stop)),
        (gap, Act::T(TransportCommand::Play)),
    ];
    let (out, under, inst) = run_sim_counted(&p, &script, gap + len, 256, 256, 1);
    assert_eq!(under, 0);
    let first = &out[0][..len];
    let second = &out[0][gap..gap + len];
    assert!(peak(first) > 0.05);
    let same = first
        .iter()
        .zip(second)
        .all(|(a, b)| a.to_bits() == b.to_bits());
    assert!(same, "the second pass sounds like the first");
    let inits = inst[0].lines.iter().filter(|l| l.message == "init").count();
    assert!(inits >= 2, "init runs again: {:?}", inst[0].lines);
}

/// M3b criterion 2, named (M3b/T7): with Luau scripts running, the audio thread never
/// allocates. The test binary's global allocator is `AllocDisabler`, and every simulated
/// device pull runs under `assert_no_alloc`, so any allocation on the audio side aborts the
/// run. The song exercises every path a script touches on the audio thread: sequenced notes
/// through the lookahead (`wait`, seeded random, a timer with a duration), live notes on the
/// one-block path, a control moved by a project edit (`on_control`) and by the script's own
/// `set_control`, a script restart (an instrument edit), a stop and a restart of the
/// transport, at two buffer sizes and with the graph on several threads.
#[test]
fn luau_scripts_running_never_allocate_on_the_audio_thread() {
    let src = format!(
        "{HARMONY_LUAU}\nfunction on_control(c, v) log('control', c, v) if v < 0.5 then set_control(c, 0.5) end end\n"
    );
    let with = |p: &Project| {
        let mut e = Edit::new(p);
        e.set_script(
            InstrumentId(0),
            Some(InstrumentScript::new(ScriptLanguage::Luau, &src)),
        )
        .unwrap();
        e.finish().0
    };
    let p = with(&super::m3b_scripts::controlled(1.0));
    let moved = {
        let mut e = Edit::new(&p);
        e.set_control_value(InstrumentId(0), ControlId(0), 0.25)
            .unwrap();
        e.finish().0
    };
    let script = vec![
        (0, Act::T(TransportCommand::Play)),
        (8_192, Act::Preview(ChannelId(0), 64, 0.8, true)),
        (16_384, Act::Preview(ChannelId(0), 64, 0.0, false)),
        (24_576, Act::P(Arc::new(moved.clone()))),
        (49_152, Act::P(Arc::new(instrument_edit(&moved)))),
        (73_728, Act::T(TransportCommand::Stop)),
        (73_728 + 2048, Act::T(TransportCommand::Play)),
    ];
    for (buffer, threads) in [(256, 1), (64, 4)] {
        let (out, underruns, inst) = run_sim_counted(&p, &script, 98_304, buffer, 256, threads);
        assert_eq!(underruns, 0, "buffer {buffer}");
        assert!(peak(&out[0]) > 0.05, "it plays: buffer {buffer}");
        let lines = &inst[0].lines;
        assert!(inst[0].running, "{lines:?}");
        assert!(lines.iter().all(|l| l.level != "error"), "{lines:?}");
    }
    // the move reached the script (read before the restart replaces the instance's log)
    let (_, _, inst) = run_sim_counted(&p, &script, 36_864, 256, 256, 1);
    assert!(
        inst[0].lines.iter().any(|l| l.message == "control 0 0.25"),
        "{:?}",
        inst[0].lines
    );
}
