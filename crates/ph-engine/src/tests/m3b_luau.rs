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
    scripted_song,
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
