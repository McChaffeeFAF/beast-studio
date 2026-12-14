//! M1 acceptance criterion 7: the reference project at 48 kHz / 256 frames.
//!
//! 16 Beast Synth channels, each holding an 8-voice chord (128 voices), two channels per
//! insert on 8 inserts with one effect each (EQ, compressor, reverb, delay, filter,
//! saturator, limiter, EQ). The engine runs on the simulated device, so the figure is the
//! engine's own processing time ÷ buffer duration (the DSP load meter).
//!
//! M2 criterion 7 (audio part, M2/T1): the same project plus 8 tempo-synced audio clips in
//! Stretch mode on 8 playlist tracks, at time ratios from 0.75 to 1.33, playing all the way
//! through; the slower half of the sources are long enough (over 10 s) to stream from
//! "disk" through the prefetch thread.
//!
//! M2 criterion 7 (automation part, M2/T7): that project plus 4 automation clips (an
//! instrument parameter sweep, an effect parameter, a channel pan and a mixer volume ride,
//! all with curves) playing the whole time.
//!
//! M3 criterion 6 (M3/T2): the reference project plus a 64-voice streamed piano part: a Beast
//! Sampler channel with one 20 s sample per key (each streamed from "disk" past its 32k-frame
//! preload) playing 64-note chords every bar, voice limit 64 (older voices are stolen with
//! fades).
//!
//! M3/T8: the same piano with controller lanes (CC1, CC11, CC64 and pitch bend, a ramped point
//! every 1/32 beat for the four bars, 2048 points) under the notes: the cost of generating the
//! lane events block by block, against the piano alone.
//!
//! M3b criterion 7 (M3b/T3, with `--features luau`): that piano with lanes running a
//! realistic Luau script (`PIANO_SCRIPT`: a velocity curve from CC1, seeded humanized
//! velocity and detune, a pitch-bend follower, a timed swell on every eighth note), against the
//! same piano unscripted. The script thread's own load (its busy time ÷ audio time) is
//! reported beside it (`*_script_thread_pct`).
//!
//! `cargo bench -p ph-engine` prints the DSP load (all cores, and one thread), then runs
//! the criterion benchmarks.

use criterion::{Criterion, criterion_group, criterion_main};
use ph_core::*;
use ph_engine::{Engine, EngineConfig, TransportCommand};
use ph_node::{AssetResolver, SampleData, SampleStream, StreamError};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

const SR: u32 = 48_000;
const BUFFER: u32 = 256;

/// Sample BPMs of the 8 audio clips' sources (the project runs at 120).
const LOOP_BPMS: [f64; 8] = [90.0, 96.0, 100.0, 108.0, 112.0, 128.0, 140.0, 160.0];

/// Generated loop `gen:loop/<bpm>`: 16 beats at that tempo, stereo, a chord with a decaying
/// noise burst on every beat. Pure function of the frame, so it can also be streamed.
fn loop_frame(bpm: f64, ch: usize, i: u64) -> f32 {
    let t = i as f64 / SR as f64;
    let beat = (t * bpm / 60.0).fract() * 60.0 / bpm;
    let tau = std::f64::consts::TAU;
    let detune = if ch == 0 { 1.0 } else { 1.003 };
    let chord: f64 = [220.0, 277.18, 329.63]
        .iter()
        .map(|f| (tau * f * t * detune).sin())
        .sum();
    let h = (i.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as f64 / (1u64 << 24) as f64 - 0.5;
    (0.1 * chord + 0.6 * h * (-beat * 30.0).exp()) as f32
}

fn loop_bpm(r: &str) -> Option<f64> {
    r.strip_prefix("gen:loop/")?.parse().ok()
}

fn loop_frames(bpm: f64) -> u64 {
    (16.0 * 60.0 / bpm * SR as f64).round() as u64
}

/// `gen:piano/<key>`: 20 s, stereo, four decaying partials of the key's pitch.
const PIANO_SECONDS: u64 = 20;

fn piano_key(r: &str) -> Option<u8> {
    r.strip_prefix("gen:piano/")?.parse().ok()
}

fn piano_frame(key: u8, ch: usize, i: u64) -> f32 {
    let t = i as f64 / SR as f64;
    let f = 440.0 * ((key as f64 - 69.0) / 12.0).exp2();
    let tau = std::f64::consts::TAU;
    let mut x = 0.0;
    for h in 1..=4 {
        let h = h as f64;
        x += 0.5 / h * (tau * h * f * t + ch as f64 * 0.3).sin() * (-t * (1.0 + h) / 3.0).exp();
    }
    (0.2 * x) as f32
}

struct PianoStream(u8);
impl SampleStream for PianoStream {
    fn frames(&self) -> u64 {
        PIANO_SECONDS * SR as u64
    }
    fn sample_rate(&self) -> f64 {
        SR as f64
    }
    fn channels(&self) -> usize {
        2
    }
    fn read(&mut self, start: u64, out: &mut [&mut [f32]]) -> Result<usize, StreamError> {
        let n = out.iter().map(|c| c.len()).min().unwrap_or(0);
        let frames = self.frames();
        for (c, o) in out.iter_mut().enumerate() {
            for (k, v) in o.iter_mut().enumerate().take(n) {
                let i = start + k as u64;
                *v = if i < frames {
                    piano_frame(self.0, c, i)
                } else {
                    0.0
                };
            }
        }
        Ok(n.min(frames.saturating_sub(start) as usize))
    }
}

struct BenchAssets;
impl AssetResolver for BenchAssets {
    fn sample(&self, r: &str) -> Result<Arc<SampleData>, String> {
        if let Some(k) = piano_key(r) {
            let n = PIANO_SECONDS * SR as u64;
            return Ok(Arc::new(SampleData {
                sample_rate: SR as f64,
                channels: (0..2)
                    .map(|c| (0..n).map(|i| piano_frame(k, c, i)).collect())
                    .collect(),
                loop_range: None,
                root_key: None,
            }));
        }
        let bpm = loop_bpm(r).ok_or_else(|| format!("no sample `{r}`"))?;
        let n = loop_frames(bpm);
        Ok(Arc::new(SampleData {
            sample_rate: SR as f64,
            channels: (0..2)
                .map(|c| (0..n).map(|i| loop_frame(bpm, c, i)).collect())
                .collect(),
            loop_range: None,
            root_key: None,
        }))
    }
    fn stream(&self, r: &str) -> Option<Result<Box<dyn SampleStream>, String>> {
        if let Some(k) = piano_key(r) {
            return Some(Ok(Box::new(PianoStream(k))));
        }
        let bpm = loop_bpm(r)?;
        Some(Ok(Box::new(LoopStream(bpm))))
    }
}

struct LoopStream(f64);
impl SampleStream for LoopStream {
    fn frames(&self) -> u64 {
        loop_frames(self.0)
    }
    fn sample_rate(&self) -> f64 {
        SR as f64
    }
    fn channels(&self) -> usize {
        2
    }
    fn read(&mut self, start: u64, out: &mut [&mut [f32]]) -> Result<usize, StreamError> {
        let n = out.iter().map(|c| c.len()).min().unwrap_or(0);
        let frames = self.frames();
        for (c, o) in out.iter_mut().enumerate() {
            for (k, v) in o.iter_mut().enumerate().take(n) {
                let i = start + k as u64;
                *v = if i < frames {
                    loop_frame(self.0, c, i)
                } else {
                    0.0
                };
            }
        }
        Ok(n.min(frames.saturating_sub(start) as usize))
    }
}

/// The reference project plus 8 stretched, tempo-synced audio clips (M2 criterion 7).
fn audio_project() -> Project {
    let mut e = Edit::new(&reference_project());
    for (k, bpm) in LOOP_BPMS.iter().enumerate() {
        let s = e
            .add_sample(SampleEntry {
                id: SampleId(0),
                path: format!("gen:loop/{bpm}"),
                name: format!("loop {bpm}"),
                frames: loop_frames(*bpm),
                sample_rate: SR,
                channels: 2,
                bpm: Some(SampleBpm {
                    value: *bpm,
                    source: BpmSource::User,
                }),
                root_key: None,
                analysis: Default::default(),
                provenance: Default::default(),
            })
            .unwrap();
        let mut a = AudioClip::new(s);
        a.tempo_sync = true;
        a.stretch = StretchMode::Stretch;
        a.gain_db = -12.0;
        e.add_audio_clip(1 + k as u32, 0, 16 * PPQ, a).unwrap();
    }
    e.finish().0
}

/// [`audio_project`] plus 4 automation clips over the whole song: a synth cutoff sweep
/// (smooth), a reverb parameter (S-curve), a channel pan and an insert volume ride (linear).
fn automated_project() -> Project {
    let base = audio_project();
    let mut e = Edit::new(&base);
    let ch = |i: usize| base.channel_order[i];
    let len = 16 * PPQ;
    let tracks = 20u32;
    let c = e
        .add_automation_clip(
            tracks,
            0,
            len,
            ParamPath::ChannelParam(ch(0), "f1_cutoff".into()),
        )
        .unwrap();
    for (k, v) in [
        (0, 800.0),
        (4, 6000.0),
        (8, 1200.0),
        (12, 9000.0),
        (16, 1500.0),
    ] {
        e.add_point(c, k * PPQ, v, CurveKind::Smooth, 0.0).unwrap();
    }
    let c = e
        .add_automation_clip(
            tracks + 1,
            0,
            len,
            ParamPath::EffectParam {
                insert: InsertId(3),
                slot: 0,
                param: "decay".into(),
            },
        )
        .unwrap();
    for (k, v) in [(0, 1.0), (8, 4.0), (16, 1.5)] {
        e.add_point(c, k * PPQ, v, CurveKind::SCurve, 0.0).unwrap();
    }
    let c = e
        .add_automation_clip(tracks + 2, 0, len, ParamPath::ChannelPan(ch(5)))
        .unwrap();
    for (k, v) in [(0, -0.8), (8, 0.8), (16, -0.8)] {
        e.add_point(c, k * PPQ, v, CurveKind::Linear, 0.0).unwrap();
    }
    let c = e
        .add_automation_clip(tracks + 3, 0, len, ParamPath::InsertVolume(InsertId(2)))
        .unwrap();
    for (k, v) in [(0, 0.8), (4, 0.4), (8, 0.8), (12, 0.5), (16, 0.8)] {
        e.add_point(c, k * PPQ, v, CurveKind::Linear, 0.0).unwrap();
    }
    e.finish().0
}

/// The reference project plus a 64-voice streamed piano (M3 criterion 6); `lanes` adds
/// dense controller lanes on the piano channel (M3/T8).
fn piano_project(lanes: bool) -> Project {
    let mut e = Edit::new(&reference_project());
    let mut inst = HausInstrument::new("Bench Piano");
    inst.settings.voice_limit = 64;
    let i = e.add_instrument(inst).unwrap();
    let mut g = Group::new("keys");
    g.amp_env.release = 0.4;
    let g = e.add_group(i, g).unwrap();
    for k in 21..=108u8 {
        e.add_zone(
            i,
            Zone::new(
                g,
                SampleRef::File(format!("gen:piano/{k}")),
                KeyRange { lo: k, hi: k },
                k,
            ),
        )
        .unwrap();
    }
    let ch = e
        .add_channel(
            "Piano",
            InstrumentSpec::MultiSampler {
                library: None,
                instrument: Some(i),
                params: [("volume".to_string(), -12.0)].into(),
            },
        )
        .unwrap();
    let pat = e.add_pattern("Piano").unwrap();
    for bar in 0..4u64 {
        // 64 keys a bar, spread over the first beat, held for the bar
        for n in 0..64u64 {
            let key = 30 + ((n * 5 + bar * 3) % 64) as u8;
            e.add_note(
                pat,
                ch,
                NoteSpec::new(key, bar * 4 * PPQ + n * 15, 4 * PPQ - n * 15),
            )
            .unwrap();
        }
    }
    if lanes {
        // four lanes, a smooth point every 30 ticks over the 4 bars (16 beats)
        for (lane, controller) in [
            Controller::Cc(1),
            Controller::Cc(11),
            Controller::Cc(64),
            Controller::PitchBend,
        ]
        .into_iter()
        .enumerate()
        {
            for i in 0..(16 * PPQ / 30) {
                let phase = (i as f64 / 24.0 + lane as f64).sin() * 0.5 + 0.5;
                e.add_cc_point(
                    pat,
                    ch,
                    CcPointSpec {
                        controller,
                        tick: i * 30,
                        value: phase,
                        curve: CurveKind::Linear,
                        tension: 0.0,
                    },
                )
                .unwrap();
            }
        }
    }
    e.add_clip(1, pat, 0).unwrap();
    e.finish().0
}

/// The realistic script of the scripted piano load (M3b/T3).
#[cfg(feature = "luau")]
const PIANO_SCRIPT: &str = r#"
local wheel, expression, bend = 0.5, 1, 0
local count = 0
function on_controller(c, v)
  if c == 1 then wheel = v
  elseif c == 11 then expression = v
  elseif c == 128 then bend = v end
end
function on_note(e)
  count += 1
  -- a velocity curve from the mod wheel, humanized from the seeded stream
  local v = e.velocity ^ (0.6 + 0.8 * wheel)
  v = math.clamp(v + 0.06 * (math.random() - 0.5), 0.05, 1)
  change_volume(e.id, 20 * math.log10(v / math.max(e.velocity, 0.01)) - 6 * (1 - expression))
  change_tune(e.id, 0.05 * (math.random() - 0.5) + 0.5 * bend)
  if count % 8 == 0 then
    for i = 1, 4 do
      wait(ms(10))
      change_volume(e.id, 0.5, true)
    end
  end
end
function on_release(e)
  if count % 100 == 0 then log("notes", count) end
end
"#;

/// The piano with lanes, running [`PIANO_SCRIPT`].
#[cfg(feature = "luau")]
fn scripted_piano_project() -> Project {
    let p = piano_project(true);
    let i = *p.instruments.keys().next().unwrap();
    let mut e = Edit::new(&p);
    e.set_script(
        i,
        Some(InstrumentScript::new(ScriptLanguage::Luau, PIANO_SCRIPT)),
    )
    .unwrap();
    e.finish().0
}

#[cfg(not(feature = "luau"))]
fn scripted_piano_project() -> Project {
    unreachable!("the scripted piano load needs --features luau")
}

/// The simulated device's waits so far, nanoseconds: for the prefetch thread and (M3b/T3)
/// for the script thread. Neither is the audio thread's work; both are taken off.
fn sim_waits() -> u64 {
    ph_engine::sim_wait_nanos() + ph_sampler::script::link::sim_wait_nanos()
}

/// Script-thread busy time so far, seconds (M3b/T3).
fn script_busy() -> f64 {
    ph_sampler::script::script_busy_nanos() as f64 * 1e-9
}

/// The loads measured: the scripted piano only with `--features luau`.
fn configurations() -> Vec<(&'static str, &'static str, usize, Load)> {
    let mut v = vec![
        ("all_cores", "all cores", 0usize, Load::Reference),
        ("one_thread", "one thread", 1, Load::Reference),
        (
            "audio_all_cores",
            "all cores, + 8 stretched audio clips",
            0,
            Load::Audio,
        ),
        (
            "audio_one_thread",
            "one thread, + 8 stretched audio clips",
            1,
            Load::Audio,
        ),
        (
            "automation_all_cores",
            "all cores, + 8 stretched clips + 4 automation clips",
            0,
            Load::AudioAutomation,
        ),
        (
            "automation_one_thread",
            "one thread, + 8 stretched clips + 4 automation clips",
            1,
            Load::AudioAutomation,
        ),
        (
            "piano_all_cores",
            "all cores, + 64-voice streamed piano",
            0,
            Load::Piano,
        ),
        (
            "piano_one_thread",
            "one thread, + 64-voice streamed piano",
            1,
            Load::Piano,
        ),
        (
            "piano_lanes_all_cores",
            "all cores, + piano with controller lanes",
            0,
            Load::PianoLanes,
        ),
        (
            "piano_lanes_one_thread",
            "one thread, + piano with controller lanes",
            1,
            Load::PianoLanes,
        ),
    ];
    if cfg!(feature = "luau") {
        v.push((
            "piano_luau_all_cores",
            "all cores, + piano with lanes and a Luau script",
            0,
            Load::PianoLuau,
        ));
        v.push((
            "piano_luau_one_thread",
            "one thread, + piano with lanes and a Luau script",
            1,
            Load::PianoLuau,
        ));
    }
    v
}

fn reference_project() -> Project {
    let mut e = Edit::new(&Project::empty("reference"));
    e.update_settings(|s| s.bpm = 120.0).unwrap();
    let pat = e.add_pattern("Chords").unwrap();
    let chords: [[u8; 8]; 4] = [
        [48, 52, 55, 59, 62, 64, 67, 71],
        [45, 48, 52, 55, 59, 60, 64, 67],
        [41, 45, 48, 52, 55, 57, 60, 64],
        [43, 47, 50, 53, 57, 59, 62, 65],
    ];
    for c in 0..16u32 {
        let params: BTreeMap<String, f64> = [
            ("osc1_wave", (c % 3) as f64),
            ("osc2_level", 0.5),
            ("osc2_fine", 7.0),
            ("f1_cutoff", 1500.0 + 300.0 * c as f64),
            ("amp_release", 0.3),
        ]
        .iter()
        .map(|(k, v)| (k.to_string(), *v))
        .collect();
        let ch = e
            .add_channel(
                &format!("Synth {c}"),
                InstrumentSpec::Synth {
                    preset: None,
                    params,
                },
            )
            .unwrap();
        e.update_channel(ch, |x| {
            x.insert = InsertId(1 + c / 2);
            x.volume = 0.3;
        })
        .unwrap();
        for (bar, chord) in chords.iter().enumerate() {
            for k in chord {
                e.add_note(pat, ch, NoteSpec::new(*k, bar as Tick * 4 * PPQ, 4 * PPQ))
                    .unwrap();
            }
        }
    }
    let fx = [
        "eq",
        "compressor",
        "reverb",
        "delay",
        "filter",
        "saturator",
        "limiter",
        "eq",
    ];
    for (i, name) in fx.iter().enumerate() {
        e.update_insert(InsertId(1 + i as u32), |ins| {
            ins.effects.push(EffectSlot {
                effect: EffectSpec::Builtin {
                    name: name.to_string(),
                    params: BTreeMap::new(),
                },
                bypass: false,
                mix: 1.0,
            })
        })
        .unwrap();
    }
    e.add_clip(0, pat, 0).unwrap();
    e.finish().0
}

/// What the engine plays: the M1 reference project, plus 8 stretched audio clips, plus 4
/// automation clips.
#[derive(Copy, Clone, PartialEq)]
enum Load {
    Reference,
    Audio,
    AudioAutomation,
    Piano,
    PianoLanes,
    PianoLuau,
}

fn engine(threads: usize, load: Load) -> (Engine, ph_engine::SimulatedDevice) {
    let (engine, mut dev) = Engine::start_simulated(
        EngineConfig {
            sample_rate: SR,
            buffer_frames: BUFFER,
            threads,
            ..EngineConfig::default()
        },
        Arc::new(BenchAssets),
    )
    .unwrap();
    let project = match load {
        Load::Reference => reference_project(),
        Load::Audio => audio_project(),
        Load::AudioAutomation => automated_project(),
        Load::Piano => piano_project(false),
        Load::PianoLanes => piano_project(true),
        Load::PianoLuau => scripted_piano_project(),
    };
    engine.set_project(Arc::new(project)).unwrap();
    engine.transport(TransportCommand::Play);
    // warm up: voices sounding, caches hot
    let trace = std::env::var_os("PH_PERF_TRACE").is_some();
    let mut warm = Vec::new();
    for _ in 0..WARMUP_BLOCKS {
        let t = Instant::now();
        dev.pull(BUFFER as usize);
        warm.push(t.elapsed().as_secs_f64());
    }
    if trace {
        let budget = BUFFER as f64 / SR as f64;
        let first: Vec<String> = warm
            .iter()
            .take(6)
            .map(|t| format!("{:.0}%", t / budget * 100.0))
            .collect();
        eprintln!("  warm-up blocks 0-5: {}", first.join(" "));
    }
    (engine, dev)
}

/// Blocks pulled before measuring.
const WARMUP_BLOCKS: usize = 200;

/// `PH_PERF_TRACE=1`: the worst blocks of a run, with where in the song they fall.
fn trace_worst(times: &[f64]) {
    if std::env::var_os("PH_PERF_TRACE").is_none() {
        return;
    }
    let budget = BUFFER as f64 / SR as f64;
    let mut idx: Vec<usize> = (0..times.len()).collect();
    idx.sort_by(|a, b| times[*b].total_cmp(&times[*a]));
    let rows: Vec<String> = idx
        .iter()
        .take(8)
        .map(|&i| {
            let at = (WARMUP_BLOCKS + i) as f64 * BUFFER as f64 / SR as f64;
            format!("{:.0}% @{at:.2}s", times[i] / budget * 100.0)
        })
        .collect();
    eprintln!("  worst blocks: {}", rows.join(", "));
}

/// Block times over `blocks` callbacks, in seconds: with the simulated device's wait for the
/// prefetch thread taken off, and as measured (`raw`).
///
/// The simulated device waits for the prefetch thread when a block is not loaded yet, and for
/// the script thread when a scripted block is not ready (so the oracle tests compare equal
/// data); that wait is the simulation's, not the audio thread's
/// work. It is summed over every thread that waited, so on all cores it can exceed the
/// block's wall time and the adjusted time is clamped at 0: the adjusted all-cores figures
/// are a lower bound, the raw ones an upper bound, and with one thread (where only the
/// pulling thread waits) the adjustment is exact.
///
/// Also returns the script thread's busy share of the audio time (M3b/T3).
fn block_times_and_script(
    threads: usize,
    blocks: usize,
    load: Load,
) -> ((Vec<f64>, Vec<f64>), f64) {
    let (engine, mut dev) = engine(threads, load);
    let busy0 = script_busy();
    let trace = std::env::var_os("PH_PERF_TRACE").is_some();
    let mut raw: Vec<f64> = Vec::new();
    let times: Vec<f64> = (0..blocks)
        .map(|_| {
            let w0 = sim_waits();
            let t = Instant::now();
            let b = dev.pull(BUFFER as usize);
            let dt = t.elapsed().as_secs_f64();
            std::hint::black_box(&b);
            let waited = (sim_waits() - w0) as f64 * 1e-9;
            raw.push(dt);
            (dt - waited).max(0.0)
        })
        .collect();
    let script_share = (script_busy() - busy0) / (blocks as f64 * BUFFER as f64 / SR as f64);
    let st = engine.stats();
    assert!(st.warnings.is_empty(), "{:?}", st.warnings);
    assert_eq!(st.underruns, 0, "streaming fell behind");
    assert_eq!(st.script_underruns, 0, "the script thread fell behind");
    if load == Load::PianoLuau {
        let running = engine.script_instances();
        assert!(
            running.len() == 1 && running[0].running,
            "the script runs: {running:?}"
        );
    }
    if trace {
        let budget = BUFFER as f64 / SR as f64;
        let worst_raw = raw.iter().copied().fold(0.0, f64::max) / budget * 100.0;
        eprintln!("  worst block before taking the prefetch wait off: {worst_raw:.0}%");
    }
    trace_worst(&times);
    ((times, raw), script_share)
}

/// Mean, median and worst DSP load (block time / buffer duration).
fn loads(times: &[f64]) -> (f64, f64, f64) {
    let budget = BUFFER as f64 / SR as f64;
    let mut sorted = times.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    let median = sorted[sorted.len() / 2];
    let worst = *sorted.last().unwrap();
    (mean / budget, median / budget, worst / budget)
}

/// `PH_PERF_OUT=<file>`: measure only (no criterion run) and write the figures as JSON for
/// `cargo xtask perf`. Each configuration is measured in 5 runs of 2000 blocks; the
/// reported figure is the median of the runs, which keeps one noisy run from deciding.
fn perf_json(path: &str) {
    let mut fields = Vec::new();
    for (label, _, threads, load) in configurations() {
        let mut scripts = Vec::new();
        let mut means = Vec::new();
        let mut medians = Vec::new();
        let mut worsts = Vec::new();
        let (mut raw_means, mut raw_worsts) = (Vec::new(), Vec::new());
        for _ in 0..5 {
            let ((adjusted, raw), script) = block_times_and_script(threads, 2000, load);
            scripts.push(script);
            let (mean, median, worst) = loads(&adjusted);
            let (raw_mean, _, raw_worst) = loads(&raw);
            means.push(mean);
            medians.push(median);
            worsts.push(worst);
            raw_means.push(raw_mean);
            raw_worsts.push(raw_worst);
        }
        let mid = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2] * 100.0
        };
        fields.push(format!(
            "  \"{label}_dsp_load_mean_pct\": {:.2},
  \"{label}_dsp_load_median_pct\": {:.2},
  \"{label}_dsp_load_worst_pct\": {:.2},
  \"{label}_dsp_load_raw_mean_pct\": {:.2},
  \"{label}_dsp_load_raw_worst_pct\": {:.2}",
            mid(&mut means),
            mid(&mut medians),
            mid(&mut worsts),
            mid(&mut raw_means),
            mid(&mut raw_worsts)
        ));
        if load == Load::PianoLuau {
            fields.push(format!(
                "  \"{label}_script_thread_pct\": {:.2}",
                mid(&mut scripts)
            ));
        }
    }
    let json = format!(
        "{{
  \"project\": \"reference: 16 synth channels x 8-voice chords, 8 inserts\",
  \"sample_rate\": {SR},
  \"buffer_frames\": {BUFFER},
{}
}}
",
        fields.join(
            ",
"
        )
    );
    std::fs::write(path, json).expect("write perf json");
}

fn bench(c: &mut Criterion) {
    if let Ok(path) = std::env::var("PH_PERF_OUT") {
        perf_json(&path);
        return;
    }
    for (_, label, threads, load) in configurations() {
        let ((adjusted, raw), script) = block_times_and_script(threads, 2000, load);
        let (mean, median, worst) = loads(&adjusted);
        let (raw_mean, _, raw_worst) = loads(&raw);
        let script = if load == Load::PianoLuau {
            format!(", script thread {:.1}%", script * 100.0)
        } else {
            String::new()
        };
        println!(
            "reference project, 48 kHz / {BUFFER} frames, {label}: DSP load {:.1}% mean, {:.1}% median, {:.1}% worst block (as measured: {:.1}% mean, {:.1}% worst){script}",
            mean * 100.0,
            median * 100.0,
            worst * 100.0,
            raw_mean * 100.0,
            raw_worst * 100.0
        );
    }
    let mut g = c.benchmark_group("reference_project_block_256");
    for (label, _, threads, load) in configurations() {
        let (_engine, mut dev) = engine(threads, load);
        g.bench_function(label, |b| b.iter(|| dev.pull(BUFFER as usize)));
    }
    g.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
