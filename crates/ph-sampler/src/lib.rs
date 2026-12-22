//! The Beast Sampler engine (M3): `ph.haus_sampler`, a [`Processor`] that plays a
//! [`HausInstrument`] from the project model.
//!
//! - [`Plan`] is the immutable real-time plan an instrument compiles to (zone lookup by key,
//!   then velocity, articulation, controller conditions and round robin at note-on).
//! - [`samples`] is how the engine hands it audio: a preload per file, the rest streamed
//!   through the host's [`StreamSource`] (the decision and its reasons are in that module).
//! - [`voice`] is the voice model: trigger, release, steal (with short fades), round robin,
//!   and the seeding rule that keeps live output bit-identical to offline renders.
//! - [`render`] is the per-voice DSP, [`env`] the envelopes, [`effects`] the per-group insert
//!   chains (which the host builds).
//!
//! # What plays (M3/T2)
//!
//! Each zone the note selects plays from `start` to `end` (backwards if `reverse`; a
//! sample-start modulation moves the start), resampled to the note's pitch: 4-point Hermite
//! in `Quality::Live`, a Kaiser-windowed sinc in `Quality::High` (as `ph.sampler`). Loops play
//! forward (with a linear crossfade over `crossfade` frames before their end, into the
//! material before their start) or ping-pong; a sustain loop (`on_release = exit`) is left at
//! note-off. Per group: a DAHDSR amp envelope (note-off releases it; one-shot zones ignore
//! note-off), a filter (TPT state-variable, 12 or 24 dB) with key tracking and its own
//! envelope, up to four LFOs. The modulation matrix adds `depth × curve(source)` to pitch,
//! volume, pan, cutoff, resonance or sample start; sources fixed for the note (velocity, key,
//! random) are summed at note-on, the others every [`CONTROL_FRAMES`] frames of the voice.
//! Velocity crossfades are fixed at note-on, controller crossfades follow the controller.
//! Release triggers fire on note-off, quieter by `release_decay_db` per second held. Round
//! robins are sequential or seeded random. Mono groups retrigger (gliding from the last pitch
//! when `portamento` is set); legato groups glide a held voice to the new key instead.
//! Voice limits steal by the group's mode, and a stolen or choked voice fades out over
//! [`FADE_SECONDS`]. Pitch bend uses the instrument's bend range; channel pressure arrives as
//! note expressions. Keyswitches and controller switches select articulations.
//!
//! # Multi-out
//!
//! Output port 0 is the main stereo output. A group with `output: n` (n ≥ 1) plays into port
//! `n` (named `out <n + 1>`); the descriptor lists ports up to the highest bus a group uses.
//! The engine passes every port and routes each to a mixer insert (`Channel.outputs`, M3/T8);
//! a host that passes fewer ports than that gets those buses mixed into port 0, so nothing
//! is lost.

pub mod bind;
pub mod effects;
pub mod env;
pub mod plan;
pub mod render;
pub mod samples;
pub mod script_info;
pub mod scripted;
mod triggers;
pub mod voice;

/// The script host (M3b): re-exported so the engine reaches it through the sampler.
pub use ph_script as script;
pub use plan::Plan;
pub use samples::{SampleSet, StreamSource, ZoneSample, load_samples, load_samples_streamed};

use effects::{Chains, GroupFx};
use env::EnvShape;
use ph_core::{HausInstrument, InstrumentId, Polyphony, Project, ZoneTrigger, midi_velocity};
use ph_dsp::interp::SincInterpolator;
use ph_node::*;
use render::{CTRL, Controls, WINDOW};
use std::sync::Arc;
use voice::{Rng, RoundRobin, Trigger, VoicePool};

/// Stable processor id.
pub const ID: &str = "ph.haus_sampler";

/// Frames of each sample preloaded when the instrument does not say (`preload_frames`):
/// 0.68 s at 48 kHz.
pub const DEFAULT_PRELOAD_FRAMES: u32 = 32_768;

/// Most voices one sampler node plays (the instrument's `voice_limit` is capped to it).
pub const MAX_VOICES: usize = 1024;

const P_VOLUME: usize = 0;
const P_PAN: usize = 1;
const P_TRANSPOSE: usize = 2;

/// The parameter list (stable ids): `volume` (dB), `pan`, `transpose` (semitones).
fn params() -> Vec<ParamInfo> {
    vec![
        ParamInfo::new("volume", "Volume", -60.0, 12.0, 0.0, ParamUnit::Decibels),
        ParamInfo::new("pan", "Pan", -1.0, 1.0, 0.0, ParamUnit::Pan),
        ParamInfo {
            stepped: true,
            ..ParamInfo::new(
                "transpose",
                "Transpose",
                -48.0,
                48.0,
                0.0,
                ParamUnit::Semitones,
            )
        },
    ]
}

/// The node descriptor for an instrument whose groups use buses up to `max_output`, with
/// one parameter `ctl.<id>` per instrument control (M3b) after the fixed three.
pub fn descriptor_with_controls(max_output: u32, controls: &[plan::PlanControl]) -> NodeDescriptor {
    let mut d = descriptor(max_output);
    for c in controls {
        let k = &c.control;
        let unit = match k.kind {
            ph_core::ControlKind::Menu => ParamUnit::Choice,
            ph_core::ControlKind::Button | ph_core::ControlKind::Switch => ParamUnit::Switch,
            _ => ParamUnit::None,
        };
        let mut info = ParamInfo::new(
            &ph_core::control_param_id(k.id),
            if k.label.is_empty() {
                &k.name
            } else {
                &k.label
            },
            k.min as f64,
            k.max as f64,
            k.value as f64,
            unit,
        );
        info.stepped = matches!(
            k.kind,
            ph_core::ControlKind::Menu
                | ph_core::ControlKind::Button
                | ph_core::ControlKind::Switch
        );
        info.choices = k.display.labels.clone();
        d.params.push(info);
    }
    d
}

/// The node descriptor for an instrument whose groups use buses up to `max_output`.
pub fn descriptor(max_output: u32) -> NodeDescriptor {
    let mut outputs = vec![PortInfo {
        name: "main".into(),
        channels: 2,
        sidechain: false,
    }];
    for n in 1..=max_output.min(ph_core::MAX_OUTPUT_BUSES - 1) {
        outputs.push(PortInfo {
            name: format!("out {}", n + 1),
            channels: 2,
            sidechain: false,
        });
    }
    NodeDescriptor {
        id: ID.into(),
        name: "Beast Sampler".into(),
        kind: NodeKind::Instrument,
        audio_inputs: Vec::new(),
        audio_outputs: outputs,
        note_input: true,
        params: params(),
    }
}

/// Builds the sampler for project instrument `id`: loads its samples through `assets`, every
/// file whole, and compiles the plan (off the audio thread). The warnings name samples that
/// failed to load (their zones stay silent). Hosts that stream use [`create_streamed`].
pub fn create(
    project: &Project,
    id: InstrumentId,
    assets: &dyn AssetResolver,
) -> Result<(HausSampler, Vec<String>), String> {
    let inst = project
        .instrument(id)
        .map_err(|e| format!("Beast Sampler: {e}"))?;
    let (samples, mut warnings) = load_samples(project, inst, assets);
    warnings.extend(plan::interim_warnings(inst));
    Ok((HausSampler::new(inst, samples), warnings))
}

/// What [`create_streamed`] calls to turn opened streams (and a voice-slot count) into the
/// host's [`StreamSource`].
pub type AttachStreams<'a> =
    dyn FnMut(Vec<Box<dyn SampleStream>>, usize) -> Option<Arc<dyn StreamSource>> + 'a;

/// [`create`] with disk streaming: long files keep only their head in memory
/// ([`load_samples_streamed`]). `attach` gets the opened streams (indexed by
/// [`ZoneSample::stream`]) and the number of voice slots that will read them, and returns the
/// host's [`StreamSource`] over them; it is not called when nothing streams. Off the audio
/// thread.
pub fn create_streamed(
    project: &Project,
    id: InstrumentId,
    assets: &dyn AssetResolver,
    attach: &mut AttachStreams<'_>,
) -> Result<(HausSampler, Vec<String>), String> {
    let inst = project
        .instrument(id)
        .map_err(|e| format!("Beast Sampler: {e}"))?;
    let (mut samples, mut warnings, streams) = load_samples_streamed(project, inst, assets);
    warnings.extend(plan::interim_warnings(inst));
    if !streams.is_empty() {
        samples.streams = attach(streams, voice_slots(inst));
    }
    Ok((HausSampler::new(inst, samples), warnings))
}

/// Voice slots a sampler for `inst` has (its voice limit, capped at [`MAX_VOICES`], plus
/// the spares stolen voices fade in): what a [`StreamSource`] must serve.
pub fn voice_slots(inst: &HausInstrument) -> usize {
    VoicePool::capacity_for((inst.settings.voice_limit.max(1) as usize).min(MAX_VOICES))
}

/// Steal and choke fades, seconds.
pub const FADE_SECONDS: f64 = 0.003;

/// `ph.haus_sampler`.
pub struct HausSampler {
    desc: NodeDescriptor,
    plan: Arc<Plan>,
    samples: SampleSet,
    params: [f64; 3],
    sample_rate: f64,
    sinc: Option<SincInterpolator>,
    pool: VoicePool,
    rr: RoundRobin,
    rng: Rng,
    ctl: Controls,
    articulation: usize,
    /// Per key: (velocity, frame it started, note id) while held, for release triggers and
    /// for a mono or legato group's return to a key still down.
    held: [Option<(f32, u64, u32)>; 128],
    /// The last note's velocity, for controller-triggered zones (M3b/T3; 1 before any note).
    last_velocity: f32,
    /// Frames since the last reset.
    clock: u64,
    /// Per group, the round-robin position of the note being triggered (`u32::MAX` = not
    /// drawn yet), whether its mono voices were cut, and whether a legato note glided its
    /// voices instead of starting new ones. Sized in `new`.
    rr_pos: Box<[u32]>,
    cut: Box<[bool]>,
    glided: Box<[bool]>,
    /// Per group: (amp, filter) envelope shapes at the sample rate (set in `activate`).
    shapes: Box<[(EnvShape, EnvShape)]>,
    /// Stream windows, `2 × WINDOW` frames per voice slot (empty when nothing streams).
    win: Box<[f32]>,
    /// Per-group insert chains.
    chains: Chains,
    /// Mono fallback for a one-channel port.
    scratch: Box<[f32]>,
    /// Control values (M3b), by index into [`Plan::controls`].
    controls: Box<[f64]>,
    /// The control values the engine last set (its parameters): what a reset returns to
    /// after the script moved a control (M3b/T3).
    param_controls: Box<[f64]>,
    /// The instrument's script (M3b), when the host attached one.
    script: Option<Box<ScriptSide>>,
    /// Control bindings to effect parameters, resolved to chain slots (M3b/T2).
    fx_binds: Vec<FxBind>,
    /// Frame in the current block of the event being handled (effect parameter events).
    frame: u32,
    /// The groups the note being started may play (M3b/T5: a script's group mask, set just
    /// before its note-on and cleared after it; bit `i` = plan group `i`).
    groups_mask: u64,
}

/// A control binding to an effect parameter, resolved: control index, binding index, plan
/// group, slot of the built chain and the effect's parameter.
#[derive(Clone, Copy, Debug)]
struct FxBind {
    control: usize,
    bind: usize,
    group: usize,
    chain: usize,
    param: ParamId,
}

/// The sampler's end of a script link (see [`script::link`]).
struct ScriptSide {
    port: script::link::ScriptPort,
    /// What the script thread needs to make the engine, handed over at `activate`.
    pending: Option<(
        script::ScriptFactory,
        String,
        String,
        Option<Arc<script::InstrumentInfo>>,
    )>,
    actions: Vec<script::Stamped<script::ScriptAction>>,
    events: Vec<Event>,
    merged: Vec<ScriptItem>,
    /// Per control (index into [`plan::Plan::controls`]), the value the script was last told
    /// or set itself (M3b/T3: the control-changed callback).
    controls: Box<[f32]>,
    /// What the new instance is taken to have been told at its first activation, when it
    /// is not the current values ([`HausSampler::set_script_baseline`], M3b/T7).
    baseline: Option<Box<[f32]>>,
}

/// One step of a scripted block: an event for the sampler, or a script action at a frame.
#[derive(Copy, Clone, Debug)]
enum ScriptItem {
    Event(Event),
    Action(u32, script::ScriptAction),
    /// The group mask of the script note-on that follows (M3b/T5).
    Groups(u32, u64),
}

impl ScriptItem {
    fn frame(&self) -> u32 {
        match self {
            ScriptItem::Event(e) => e.frame,
            ScriptItem::Action(f, _) | ScriptItem::Groups(f, _) => *f,
        }
    }
}

/// Room for one block's events and actions on a scripted sampler.
const SCRIPT_EVENTS: usize = 2048;

impl HausSampler {
    /// A sampler over a compiled instrument and its loaded samples.
    pub fn new(inst: &HausInstrument, samples: SampleSet) -> Self {
        let plan = Arc::new(Plan::compile(inst, &samples));
        let groups = plan.groups.len();
        let desc = descriptor_with_controls(plan.max_output, &plan.controls);
        let defaults = desc.params.iter().map(|p| p.default).collect::<Vec<_>>();
        let controls = defaults[3..].to_vec().into_boxed_slice();
        let mut s = Self {
            desc,
            pool: VoicePool::new(plan.voice_limit.min(MAX_VOICES)),
            rr: RoundRobin::new(groups),
            rng: Rng::new(0),
            articulation: plan.default_articulation,
            plan,
            samples,
            params: [defaults[0], defaults[1], defaults[2]],
            sample_rate: 48_000.0,
            sinc: None,
            ctl: Controls::default(),
            held: [None; 128],
            last_velocity: 1.0,
            clock: 0,
            rr_pos: vec![u32::MAX; groups].into_boxed_slice(),
            cut: vec![false; groups].into_boxed_slice(),
            glided: vec![false; groups].into_boxed_slice(),
            shapes: Box::new([]),
            win: Box::new([]),
            chains: Chains::default(),
            scratch: Box::new([]),
            param_controls: controls.clone(),
            controls,
            script: None,
            fx_binds: Vec::new(),
            frame: 0,
            groups_mask: script::ALL_GROUPS,
        };
        s.ctl.bound = bind::Live::new(&s.plan.bind);
        s.sync_params();
        s.reset_controllers();
        s
    }

    /// Controllers, bend and pressure back to the instrument's starting values.
    fn reset_controllers(&mut self) {
        self.ctl.cc = [0.0; 128];
        for &(c, v) in &self.plan.initial_cc {
            self.ctl.cc[c as usize] = v;
        }
        self.ctl.bend = 0.0;
        self.ctl.aftertouch = 0.0;
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// The voices (active or not), for inspection.
    pub fn voices(&self) -> &[voice::Voice] {
        &self.pool.voices
    }

    /// Voices sounding now (fading ones included).
    pub fn active_voices(&self) -> usize {
        self.pool.active()
    }

    /// The articulation in effect (index into the instrument's articulations).
    pub fn articulation(&self) -> usize {
        self.articulation
    }

    /// Bytes of sample data this sampler holds in memory (heads and whole files).
    pub fn resident_bytes(&self) -> usize {
        self.samples.resident_bytes() + self.win.len() * 4
    }

    /// Installs group `group`'s insert chain (index into [`Plan::groups`]): effect
    /// processors and their dry/wet mix, in order. The host builds them (see
    /// [`effects`]). Call before `activate`, off the audio thread.
    pub fn set_group_effects(&mut self, group: usize, chain: Vec<(Box<dyn Processor>, f32)>) {
        let n = self.plan.groups.len();
        self.chains.chains.resize_with(n, Vec::new);
        if let Some(c) = self.chains.chains.get_mut(group) {
            *c = chain
                .into_iter()
                .map(|(fx, mix)| GroupFx::new(fx, mix))
                .collect();
        }
        self.resolve_fx_binds();
        // sized for the block length of the last activation (none yet: the minimum)
        self.size_fx_queues(self.scratch.len());
    }

    /// Matches control bindings to effect parameters with the built chains: the host leaves
    /// bypassed slots out, so the model's slot `k` is the chain's slot `k − bypassed before
    /// it`; a parameter the effect does not have is left out. Off the audio thread.
    fn resolve_fx_binds(&mut self) {
        self.fx_binds.clear();
        for (ci, c) in self.plan.controls.iter().enumerate() {
            for (bi, b) in c.binds.iter().enumerate() {
                let bind::Slot::Effect { group, slot, param } = &b.slot else {
                    continue;
                };
                let Some(g) = self.plan.groups.get(*group) else {
                    continue;
                };
                if g.effects.get(*slot).is_none_or(|e| e.bypass) {
                    continue;
                }
                let chain = g.effects[..*slot].iter().filter(|e| !e.bypass).count();
                let Some(fx) = self.chains.chains.get(*group).and_then(|c| c.get(chain)) else {
                    continue;
                };
                if let Some(pid) = fx.fx.descriptor().param_id(param) {
                    self.fx_binds.push(FxBind {
                        control: ci,
                        bind: bi,
                        group: *group,
                        chain,
                        param: pid,
                    });
                }
            }
        }
    }

    /// Sizes each bound slot's event queue: every binding on it moving at each automation
    /// step of a `max_frames` block, plus room for controller moves. Off the audio thread.
    fn size_fx_queues(&mut self, max_frames: usize) {
        let steps = max_frames / 32 + 2;
        for k in 0..self.fx_binds.len() {
            let f = self.fx_binds[k];
            let n = self
                .fx_binds
                .iter()
                .filter(|g| g.group == f.group && g.chain == f.chain)
                .count();
            if let Some(slot) = self
                .chains
                .chains
                .get_mut(f.group)
                .and_then(|c| c.get_mut(f.chain))
            {
                slot.reserve(n * steps * 2);
            }
        }
    }

    /// The value effect binding `f` gives its parameter now.
    fn fx_value(&self, f: &FxBind) -> f64 {
        let c = &self.plan.controls[f.control];
        let x = c.control.normalised(self.controls[f.control] as f32);
        c.binds[f.bind].map.map_normalised(x) as f64
    }

    /// Sends every effect binding's value to its effect at once (after activation).
    fn apply_fx_now(&mut self) {
        for k in 0..self.fx_binds.len() {
            let f = self.fx_binds[k];
            let v = self.fx_value(&f);
            if let Some(slot) = self
                .chains
                .chains
                .get_mut(f.group)
                .and_then(|c| c.get_mut(f.chain))
            {
                slot.fx.set_param(f.param, v);
            }
        }
    }

    /// The effect parameters of control `index` (just moved) as events at the current frame.
    /// Real-time.
    fn queue_fx(&mut self, index: usize) {
        for k in 0..self.fx_binds.len() {
            let f = self.fx_binds[k];
            if f.control != index {
                continue;
            }
            let v = self.fx_value(&f);
            let frame = self.frame;
            if let Some(slot) = self
                .chains
                .chains
                .get_mut(f.group)
                .and_then(|c| c.get_mut(f.chain))
            {
                slot.queue(Event {
                    frame,
                    kind: EventKind::Param {
                        id: f.param,
                        value: v,
                    },
                });
            }
        }
    }

    fn sync_params(&mut self) {
        self.ctl.volume = 10f32.powf(self.params[P_VOLUME] as f32 / 20.0);
        self.ctl.pan = self.params[P_PAN] as f32;
        if !self.plan.controls.is_empty() {
            self.ctl
                .bound
                .compute(&self.plan.controls, &self.controls, &self.plan.bind);
            self.sync_envelopes();
        }
    }

    /// The envelopes new notes start with, when a control binds an envelope stage.
    /// Real-time (no allocation).
    fn sync_envelopes(&mut self) {
        for (g, (amp, fenv)) in self.ctl.bound.envs.iter().enumerate() {
            if let Some(s) = self.shapes.get_mut(g) {
                *s = (
                    EnvShape::new(amp, self.sample_rate),
                    fenv.as_ref()
                        .map(|e| EnvShape::new(e, self.sample_rate))
                        .unwrap_or_default(),
                );
            }
        }
    }

    /// Attaches the instrument's script (M3b): the host made the link and keeps its feed;
    /// the engine is made from `(factory, language, source)` on the script thread when this
    /// sampler is activated. Off the audio thread.
    pub fn attach_script(
        &mut self,
        port: script::link::ScriptPort,
        factory: script::ScriptFactory,
        language: &str,
        source: &str,
    ) {
        self.attach_script_with(port, factory, language, source, None);
    }

    /// [`HausSampler::attach_script`] with what the script may know about the instrument
    /// (M3b/T5: groups, zones, controls, persistent values; the KSP engine uses it).
    pub fn attach_script_with(
        &mut self,
        port: script::link::ScriptPort,
        factory: script::ScriptFactory,
        language: &str,
        source: &str,
        instrument: Option<Arc<script::InstrumentInfo>>,
    ) {
        self.script = Some(Box::new(ScriptSide {
            port,
            pending: Some((factory, language.into(), source.into(), instrument)),
            actions: Vec::with_capacity(SCRIPT_EVENTS),
            events: Vec::with_capacity(SCRIPT_EVENTS),
            merged: Vec::with_capacity(SCRIPT_EVENTS),
            controls: self.controls.iter().map(|v| *v as f32).collect(),
            baseline: None,
        }));
    }

    /// What the attached script is taken to have been told of each control (M3b/T7):
    /// `value(control id)` gives a control's earlier value, `None` keeps its current one.
    /// A control whose value differs reaches the script as a move at the first block, after
    /// its `init`, exactly as if the script had started at the earlier value and the control
    /// had then been moved. The engine uses it when a control moves before the audio thread
    /// started the plan with the script's previous instance: that plan never ran, so its
    /// instance is remade here at the new value, and without this the move would be folded
    /// into the restart (no `on ui_control`). Off the audio thread; no-op when unscripted.
    pub fn set_script_baseline(&mut self, value: impl Fn(ph_core::ControlId) -> Option<f64>) {
        let Some(sc) = self.script.as_deref_mut() else {
            return;
        };
        if sc.pending.is_none() {
            return; // the instance has started: it was told what it was told
        }
        let told: Box<[f32]> = self
            .plan
            .controls
            .iter()
            .zip(self.controls.iter())
            .map(|(c, now)| match value(c.control.id) {
                Some(v) => c.control.snap(v as f32),
                None => *now as f32,
            })
            .collect();
        sc.baseline = Some(told);
    }

    /// True when a script is attached.
    pub fn scripted(&self) -> bool {
        self.script.is_some()
    }

    /// Runs one block's events through the script (M3b): note-ons and note-offs from the
    /// host go to the script as live input; what the script plays comes back as actions,
    /// merged with the block's other events. Real-time (never waits on a real device).
    fn script_events(&mut self, n: usize, events: &[Event]) {
        // an all-notes-off at the block start resets the clock before the block's time
        // is taken (the engine sends it at frame 0)
        if events
            .first()
            .is_some_and(|e| e.frame == 0 && matches!(e.kind, EventKind::AllNotesOff))
        {
            self.clear();
        }
        let Some(sc) = self.script.as_deref_mut() else {
            return;
        };
        let t0 = self.clock;
        sc.port.begin();
        sc.events.clear();
        // controls moved since the last block other than by this block's events (a project
        // edit sets the parameter between blocks): the script hears of them at the block's
        // start (M3b/T3)
        for (i, told) in sc.controls.iter_mut().enumerate() {
            if let (Some(v), Some(c)) = (self.controls.get(i), self.plan.controls.get(i))
                && *v as f32 != *told
            {
                *told = *v as f32;
                sc.port.live(
                    t0,
                    script::ScriptEvent::Control {
                        control: c.control.id.0,
                        value: *told,
                    },
                );
            }
        }
        for e in events {
            let at = t0 + e.frame as u64;
            match e.kind {
                EventKind::NoteOn {
                    note_id,
                    key,
                    velocity,
                    pan,
                    fine_pitch,
                } => sc.port.live(
                    at,
                    script::ScriptEvent::NoteOn {
                        id: note_id,
                        key,
                        velocity,
                        pan,
                        tune: fine_pitch / 100.0,
                    },
                ),
                EventKind::NoteOff {
                    note_id,
                    key,
                    velocity,
                } => sc.port.live(
                    at,
                    script::ScriptEvent::NoteOff {
                        id: note_id,
                        key,
                        velocity,
                    },
                ),
                EventKind::AllNotesOff if e.frame == 0 => {}
                _ => {
                    // a control moved by its parameter or its controller: the script hears
                    // of it on the one-block path (M3b/T3)
                    let port = &mut sc.port;
                    scripted::control_news(
                        &self.plan,
                        self.params.len(),
                        &mut sc.controls,
                        e,
                        |control, value| {
                            port.live(at, script::ScriptEvent::Control { control, value });
                        },
                    );
                    if sc.events.len() < sc.events.capacity() {
                        sc.events.push(*e);
                    }
                }
            }
        }
        sc.port.end_inputs(t0 + n as u64);
        sc.actions.clear();
        sc.port.take(t0, t0 + n as u64, &mut sc.actions);
        // merge: the block's own events first at equal frames, then the script's actions
        sc.merged.clear();
        let mut k = 0;
        for a in &sc.actions {
            let frame = (a.time.saturating_sub(t0) as usize).min(n.saturating_sub(1)) as u32;
            let (item, then) = match a.item {
                script::ScriptAction::NoteOn {
                    id,
                    key,
                    velocity,
                    tune,
                    volume,
                    pan,
                    groups,
                } => {
                    if groups != script::ALL_GROUPS && sc.merged.len() < sc.merged.capacity() {
                        // flushed in order below: the mask must precede its note-on
                        while k < sc.events.len() && sc.events[k].frame <= frame {
                            if sc.merged.len() < sc.merged.capacity() {
                                sc.merged.push(ScriptItem::Event(sc.events[k]));
                            }
                            k += 1;
                        }
                        sc.merged.push(ScriptItem::Groups(frame, groups));
                    }
                    (
                        ScriptItem::Event(Event {
                            frame,
                            kind: EventKind::NoteOn {
                                note_id: id,
                                key,
                                velocity,
                                pan,
                                fine_pitch: tune * 100.0,
                            },
                        }),
                        // the note's own volume change, once its voices exist
                        (volume != 0.0).then_some(ScriptItem::Action(
                            frame,
                            script::ScriptAction::Volume {
                                id,
                                db: volume,
                                relative: false,
                            },
                        )),
                    )
                }
                script::ScriptAction::NoteOff { id, key, velocity } => (
                    ScriptItem::Event(Event {
                        frame,
                        kind: EventKind::NoteOff {
                            note_id: id,
                            key,
                            velocity,
                        },
                    }),
                    None,
                ),
                other => (ScriptItem::Action(frame, other), None),
            };
            while k < sc.events.len() && sc.events[k].frame <= frame {
                if sc.merged.len() < sc.merged.capacity() {
                    sc.merged.push(ScriptItem::Event(sc.events[k]));
                }
                k += 1;
            }
            for i in std::iter::once(item).chain(then) {
                if sc.merged.len() < sc.merged.capacity() {
                    sc.merged.push(i);
                }
            }
        }
        while k < sc.events.len() {
            if sc.merged.len() < sc.merged.capacity() {
                sc.merged.push(ScriptItem::Event(sc.events[k]));
            }
            k += 1;
        }
    }

    /// The control at `index` moved to `value` (a parameter, automation or its controller).
    fn set_control(&mut self, index: usize, value: f64) {
        if let (Some(c), Some(v)) = (self.plan.controls.get(index), self.controls.get_mut(index)) {
            *v = c.control.snap(value as f32) as f64;
            self.sync_params();
            if !self.fx_binds.is_empty() {
                self.queue_fx(index);
            }
        }
    }

    /// Back to the state right after `activate`: no voices, round robins and RNG at the
    /// seed, controllers at 0, default articulation, effect tails cleared. Real-time.
    fn clear(&mut self) {
        if let Some(s) = self.samples.streams.as_deref() {
            for (i, v) in self.pool.voices.iter_mut().enumerate() {
                if v.active {
                    render::finish(v, i, Some(s));
                }
            }
        }
        self.pool.reset();
        self.rr.reset();
        self.rng.reset();
        self.reset_controllers();
        self.held = [None; 128];
        self.last_velocity = 1.0;
        self.articulation = self.plan.default_articulation;
        self.clock = 0;
        self.chains.reset();
        self.script_clear();
    }

    /// Starts the zones of `trigger` for one note. Real-time.
    #[allow(clippy::too_many_arguments)]
    fn start_note(
        &mut self,
        note_id: u32,
        key: u8,
        velocity: f32,
        pan: f32,
        fine: f32,
        trigger: ZoneTrigger,
        held_seconds: f64,
        mono_only: bool,
    ) {
        if trigger == ZoneTrigger::Attack {
            self.last_velocity = velocity;
        }
        self.start_zones(
            None,
            note_id,
            key,
            velocity,
            pan,
            fine,
            trigger,
            held_seconds,
            mono_only,
        );
    }

    /// [`Self::start_note`], or with `cc_zone` the one controller-triggered zone (M3b/T3).
    /// Real-time.
    #[allow(clippy::too_many_arguments)]
    fn start_zones(
        &mut self,
        cc_zone: Option<u32>,
        note_id: u32,
        key: u8,
        velocity: f32,
        pan: f32,
        fine: f32,
        trigger: ZoneTrigger,
        held_seconds: f64,
        mono_only: bool,
    ) {
        let vel7 = midi_velocity(velocity);
        // the `first` and `legato` conditions (M3b/T3): is a key other than this one down?
        let others_held = self
            .held
            .iter()
            .enumerate()
            .any(|(k, h)| k != key as usize && h.is_some());
        self.rr_pos.fill(u32::MAX);
        self.cut.fill(false);
        self.glided.fill(false);
        let plan = self.plan.clone();
        // one random draw per note, only when something uses it (keeps the round-robin
        // sequence of instruments without random sources as it was)
        let random = if plan.uses_random {
            self.rng.unit()
        } else {
            0.0
        };
        let one = cc_zone.map(|z| [z]);
        let zones: &[u32] = match &one {
            Some(z) => z,
            None => plan.zones_for(key, trigger),
        };
        for &zi in zones {
            let z = &plan.zones[zi as usize];
            if vel7 < z.vel_lo || vel7 > z.vel_hi || !plan.group_plays(z.group, self.articulation) {
                continue;
            }
            if cc_zone.is_none()
                && trigger == ZoneTrigger::Attack
                && match z.trigger {
                    ZoneTrigger::First => others_held,
                    ZoneTrigger::Legato => !others_held,
                    _ => false,
                }
            {
                continue;
            }
            if !z
                .cc_conditions
                .iter()
                .all(|c| (c.lo..=c.hi).contains(&self.ctl.cc[c.controller as usize & 127]))
            {
                continue;
            }
            let gi = z.group;
            if gi < 64 && self.groups_mask & (1u64 << gi) == 0 {
                continue;
            }
            let g = &plan.groups[gi];
            // a return to a held key moves only the mono and legato groups' voices
            if mono_only && g.polyphony == Polyphony::Poly {
                continue;
            }
            if let Some(p) = z.round_robin {
                if self.rr_pos[gi] == u32::MAX {
                    self.rr_pos[gi] = self.rr.advance(gi, g.rr_len, g.round_robin, &mut self.rng);
                }
                if self.rr_pos[gi] != p {
                    continue;
                }
            }
            let Some(si) = z.sample else {
                continue;
            };
            let Some(s) = self.samples.samples.get(si) else {
                continue;
            };
            if z.end <= z.start {
                continue;
            }
            let vel_xfade =
                render::crossfade_gain(&z.crossfades, velocity, &self.ctl.cc, Some(true));
            if vel_xfade <= 0.0 {
                continue;
            }
            let semis = key as f64 - z.root_key as f64
                + z.transpose
                + plan.transpose
                + self.params[P_TRANSPOSE]
                + fine as f64 / 100.0;
            let ratio = s.sample_rate() / self.sample_rate;
            let glide_frames = (g.portamento as f64 * self.sample_rate).round();
            // mono and legato groups: one note at a time
            let mut glide_from = None;
            if g.polyphony != Polyphony::Poly && trigger == ZoneTrigger::Attack {
                if self.glided[gi] {
                    continue;
                }
                if !self.cut[gi] {
                    self.cut[gi] = true;
                    let held = self
                        .pool
                        .voices
                        .iter()
                        .any(|v| v.counts() && v.group == gi && v.held);
                    if g.polyphony == Polyphony::Legato && held {
                        // glide the held voices to the new note; no new voices
                        self.glided[gi] = true;
                        for v in self
                            .pool
                            .voices
                            .iter_mut()
                            .filter(|v| v.counts() && v.group == gi && v.held)
                        {
                            let vz = &plan.zones[v.zone];
                            let old = v.key as f64 - vz.root_key as f64;
                            let new = key as f64 - vz.root_key as f64;
                            let base = v.step / (old / 12.0).exp2();
                            v.step = base * (new / 12.0).exp2();
                            v.glide += old - new;
                            v.glide_step = if glide_frames >= 1.0 {
                                v.glide / glide_frames
                            } else {
                                v.glide
                            };
                            v.note_id = note_id;
                            v.key = key;
                        }
                        continue;
                    }
                    // the newest sounding voice is where a mono glide starts from
                    if g.portamento > 0.0
                        && let Some(v) = self
                            .pool
                            .voices
                            .iter()
                            .filter(|v| v.counts() && v.group == gi)
                            .max_by_key(|v| v.order)
                    {
                        let vz = &plan.zones[v.zone];
                        let from = v.key as f64 - vz.root_key as f64 + v.glide;
                        glide_from = Some(from - (key as f64 - z.root_key as f64));
                    }
                    self.pool.choke_group(gi);
                }
            }
            let mut step = (semis / 12.0).exp2() * ratio;
            let pos = if z.reverse {
                step = -step;
                (z.end - 1) as f64
            } else {
                z.start as f64
            };
            let mut level = plan.gain * g.gain * z.gain * velocity;
            if trigger == ZoneTrigger::Release && z.release_decay_db > 0.0 {
                level *= 10f32.powf(-z.release_decay_db * held_seconds as f32 / 20.0);
            }
            let note_pan = plan.pan + z.pan + pan;
            let Some(slot) = self.pool.trigger(
                &plan,
                Trigger {
                    note_id,
                    key,
                    zone: zi as usize,
                    group: gi,
                    bus: g.output,
                    pos,
                    step,
                    gain: [level, level],
                },
            ) else {
                continue;
            };
            let (mut amp, fenv) = self.shapes.get(gi).copied().unwrap_or_default();
            if let Some(s) = self.ctl.script_group.get(gi) {
                // the script's envelope stages (M3b/T3), for notes from now on
                let frames = |sec: f32| (sec as f64 * self.sample_rate).round() as u32;
                if let Some(a) = s.attack {
                    amp.attack = frames(a);
                }
                if let Some(r) = s.release {
                    amp.release = frames(r);
                }
            }
            let v = &mut self.pool.voices[slot];
            v.velocity = velocity;
            v.random = random;
            v.pressure = 0.0;
            v.level = level;
            v.note_pan = note_pan;
            v.vel_xfade = vel_xfade;
            v.amp.start(amp);
            v.fenv.start(fenv);
            v.lfo_phase = [0.0; plan::MAX_LFOS];
            v.lfo_rng = (random.to_bits() as u64) << 32 | zi as u64;
            for h in v.lfo_hold.iter_mut() {
                *h = (render::splitmix(&mut v.lfo_rng) >> 40) as f32 / (1u64 << 23) as f32 - 1.0;
            }
            v.age = 0;
            for f in v.filt.iter_mut() {
                f.reset();
            }
            v.glide = glide_from.unwrap_or(0.0);
            v.glide_step = if glide_frames >= 1.0 {
                v.glide / glide_frames
            } else {
                v.glide
            };
            v.ctrl = 0;
            v.looping = z.looping.is_some() && trigger == ZoneTrigger::Attack;
            if trigger == ZoneTrigger::Release {
                v.held = false;
            }
            v.fixed = render::modulate(&g.routes, true, v, &self.ctl, &[0.0; plan::MAX_LFOS]);
            let offset = render::start_offset(&g.routes, v, &self.ctl);
            if offset > 0.0 {
                v.pos = if z.reverse {
                    (v.pos - offset).max(z.start as f64)
                } else {
                    (v.pos + offset).min((z.end - 1) as f64)
                };
            }
            // start fetching the stream where the head ends
            if let (Some(src), Some(streams)) = (s.stream, self.samples.streams.as_deref())
                && !s.complete
            {
                streams.want(slot, src, s.head.frames() as u64, false);
                v.win_start = i64::MIN;
            }
        }
    }

    fn event(&mut self, e: &Event) {
        match e.kind {
            EventKind::NoteOn {
                note_id,
                key,
                velocity,
                pan,
                fine_pitch,
            } => {
                if let Some(a) = self.plan.keyswitch(key) {
                    self.articulation = a;
                    return;
                }
                if let Some(h) = self.held.get_mut(key as usize) {
                    *h = Some((velocity, self.clock + e.frame as u64, note_id));
                }
                self.start_note(
                    note_id,
                    key,
                    velocity,
                    pan,
                    fine_pitch,
                    ZoneTrigger::Attack,
                    0.0,
                    false,
                );
            }
            EventKind::NoteOff { note_id, key, .. } => {
                let plan = self.plan.clone();
                let leaving = self.held.get_mut(key as usize).and_then(|h| h.take());
                // mono and legato groups: letting go of the sounding key while an earlier one
                // is still down returns to that key (a retrigger for mono, a glide for
                // legato), and the voices it moves are no longer this note's to release
                let sounding = self.pool.voices.iter().any(|v| {
                    v.counts()
                        && v.held
                        && v.note_id == note_id
                        && plan.groups[v.group].polyphony != Polyphony::Poly
                        // a one-shot (a drum hit) plays out: letting go of its key does not
                        // bring an older one back
                        && !plan.zones[v.zone].one_shot
                });
                if sounding
                    && let Some((k2, (vel2, _, id2))) = self
                        .held
                        .iter()
                        .enumerate()
                        .filter_map(|(k, h)| h.map(|h| (k, h)))
                        .max_by_key(|(_, h)| h.1)
                {
                    self.start_note(
                        id2,
                        k2 as u8,
                        vel2,
                        0.0,
                        0.0,
                        ZoneTrigger::Attack,
                        0.0,
                        true,
                    );
                }
                self.pool.release(&plan, note_id);
                if let Some((velocity, t0, _)) = leaving {
                    let held =
                        (self.clock + e.frame as u64).saturating_sub(t0) as f64 / self.sample_rate;
                    self.start_note(
                        note_id,
                        key,
                        velocity,
                        0.0,
                        0.0,
                        ZoneTrigger::Release,
                        held,
                        false,
                    );
                }
            }
            EventKind::AllNotesOff => self.clear(),
            EventKind::Param { id, value } => self.set_param(id, value),
            EventKind::Cc { controller, value } => {
                let c = controller as usize & 127;
                let before = self.ctl.cc[c];
                self.ctl.cc[c] = value;
                // controller-triggered zones (M3b/T3)
                if !self.plan.cc_zones.is_empty() {
                    self.cc_triggers(controller, before, value);
                }
                for i in 0..self.plan.controls.len() {
                    let k = &self.plan.controls[i].control;
                    if k.cc == Some(controller) {
                        let v = k.from_normalised(value) as f64;
                        self.set_control(i, v);
                    }
                }
                for (i, a) in self.plan.articulations.iter().enumerate() {
                    if let ph_core::ArticulationTrigger::Cc {
                        controller: ac,
                        lo,
                        hi,
                    } = a.trigger
                        && ac as usize == c
                        && (lo..=hi).contains(&value)
                    {
                        self.articulation = i;
                    }
                }
            }
            EventKind::PitchBend { value } => self.ctl.bend = value.clamp(-1.0, 1.0),
            EventKind::NoteExpression {
                note_id,
                kind: NoteExpressionKind::Pressure,
                value,
            } => {
                let value = value.clamp(0.0, 1.0);
                self.ctl.aftertouch = value;
                for v in self
                    .pool
                    .voices
                    .iter_mut()
                    .filter(|v| v.active && v.note_id == note_id)
                {
                    v.pressure = value;
                }
            }
            EventKind::NoteExpression { .. } => {}
        }
    }

    /// Renders every active voice into its port (or its group's chain buffer) over
    /// `from..to`. Real-time.
    fn render(&mut self, out: &mut [&mut [&mut [f32]]], from: usize, to: usize) {
        let ports = out.len();
        let streams = self.samples.streams.as_deref();
        let sinc = self.sinc.as_ref();
        for (slot, v) in self.pool.voices.iter_mut().enumerate() {
            if !v.active {
                continue;
            }
            let z = &self.plan.zones[v.zone];
            let Some(s) = z.sample.and_then(|s| self.samples.samples.get(s)) else {
                v.active = false;
                continue;
            };
            let win: &mut [f32] = if self.win.is_empty() {
                &mut []
            } else {
                &mut self.win[slot * 2 * WINDOW..(slot + 1) * 2 * WINDOW]
            };
            if let Some(b) = self.chains.buffer_of.get(v.group).copied().flatten() {
                let (l, r) = self.chains.buffer(b, to);
                render::render_voice(
                    v, slot, &self.plan, s, streams, win, sinc, &self.ctl, l, r, from, to,
                );
                continue;
            }
            let port = if (v.bus as usize) < ports {
                v.bus as usize
            } else {
                0
            };
            let Some(o) = out.get_mut(port) else {
                continue;
            };
            match &mut o[..] {
                [l, r, ..] => render::render_voice(
                    v, slot, &self.plan, s, streams, win, sinc, &self.ctl, l, r, from, to,
                ),
                [m] => {
                    let r = &mut self.scratch[..to];
                    render::render_voice(
                        v, slot, &self.plan, s, streams, win, sinc, &self.ctl, m, r, from, to,
                    );
                }
                [] => {}
            }
        }
    }
}

impl Processor for HausSampler {
    fn descriptor(&self) -> &NodeDescriptor {
        &self.desc
    }

    fn activate(&mut self, info: &ActivateInfo) {
        if let Some(sc) = self.script.as_deref_mut() {
            sc.port.set_live_latency(info.max_frames as u64);
            if let Some((factory, language, source, instrument)) = sc.pending.take() {
                sc.port.start(script::link::ScriptSpec {
                    factory,
                    language,
                    source,
                    instrument,
                    config: script::HostConfig {
                        sample_rate: info.sample_rate,
                        seed: script::script_seed(info.seed),
                        budget: script::Budget::default(),
                    },
                });
            }
        }
        self.sample_rate = info.sample_rate;
        self.ctl.sample_rate = info.sample_rate;
        self.rng = Rng::new(info.seed);
        self.pool = VoicePool::new(self.plan.voice_limit.min(MAX_VOICES));
        self.pool.fade_frames = (FADE_SECONDS * info.sample_rate).round().max(1.0) as u32;
        self.sinc = match info.quality {
            Quality::Live => None,
            Quality::High => Some(SincInterpolator::new(
                render::SINC_HALF_WIDTH,
                render::SINC_MAX_STRETCH,
            )),
        };
        self.shapes = self
            .plan
            .groups
            .iter()
            .map(|g| {
                (
                    EnvShape::new(&g.amp_env, info.sample_rate),
                    g.filter_env
                        .as_ref()
                        .map(|e| EnvShape::new(e, info.sample_rate))
                        .unwrap_or_default(),
                )
            })
            .collect();
        self.sync_envelopes();
        let streamed =
            self.samples.streams.is_some() && self.samples.samples.iter().any(|s| !s.complete);
        self.win = if streamed {
            vec![0.0; self.pool.voices.len() * 2 * WINDOW].into_boxed_slice()
        } else {
            Box::new([])
        };
        self.scratch = vec![0.0; info.max_frames.max(1)].into_boxed_slice();
        self.chains.activate(self.plan.groups.len(), info);
        self.size_fx_queues(info.max_frames);
        self.clear();
        self.script_activate();
        self.apply_fx_now();
    }

    fn process(&mut self, ctx: &ProcessContext, io: &mut ProcessIo<'_, '_>) -> ProcessStatus {
        silence(io);
        let n = ctx.frames;
        let fx = !self.chains.is_empty();
        if fx {
            self.chains.begin(n);
        }
        let mut at = 0usize;
        if self.script.is_some() {
            self.script_events(n, io.events);
            let sc = self.script.as_deref_mut().expect("checked");
            let merged = std::mem::take(&mut sc.merged);
            for item in &merged {
                let f = (item.frame() as usize).min(n);
                if f > at {
                    self.render(io.outputs, at, f);
                    at = f;
                }
                self.frame = f as u32;
                match item {
                    ScriptItem::Event(e) => {
                        self.event(e);
                        self.groups_mask = script::ALL_GROUPS;
                    }
                    ScriptItem::Action(_, a) => self.apply_script(*a),
                    ScriptItem::Groups(_, m) => self.groups_mask = *m,
                }
            }
            if let Some(sc) = self.script.as_deref_mut() {
                sc.merged = merged;
            }
        } else {
            for e in io.events {
                let f = (e.frame as usize).min(n);
                if f > at {
                    self.render(io.outputs, at, f);
                    at = f;
                }
                self.frame = f as u32;
                self.event(e);
            }
        }
        self.frame = 0;
        if at < n {
            self.render(io.outputs, at, n);
        }
        let mut tail = false;
        if fx {
            let ports = io.outputs.len();
            for g in 0..self.plan.groups.len() {
                if self.chains.buffer_of.get(g).copied().flatten().is_none() {
                    continue;
                }
                let bus = self.plan.groups[g].output as usize;
                let port = if bus < ports { bus } else { 0 };
                let Some(o) = io.outputs.get_mut(port) else {
                    continue;
                };
                tail |= match &mut o[..] {
                    [l, r, ..] => self.chains.run(g, ctx, l, r),
                    [m] => {
                        let r = &mut self.scratch[..n];
                        self.chains.run(g, ctx, m, r)
                    }
                    [] => false,
                };
            }
        }
        self.clock += n as u64;
        if tail || self.pool.voices.iter().any(|v| v.active) {
            ProcessStatus::Continue
        } else {
            ProcessStatus::Sleep
        }
    }

    fn set_param(&mut self, id: ParamId, value: f64) {
        let i = id.0 as usize;
        if i >= self.params.len() {
            let j = i - self.params.len();
            self.set_control(j, value);
            if let (Some(p), Some(v)) = (self.param_controls.get_mut(j), self.controls.get(j)) {
                *p = *v;
            }
        } else if let Some(p) = self.desc.params.get(i) {
            self.params[i] = p.clamp(value);
            self.sync_params();
        }
    }

    fn param(&self, id: ParamId) -> f64 {
        let i = id.0 as usize;
        match self.params.get(i) {
            Some(v) => *v,
            None => self
                .controls
                .get(i - self.params.len())
                .copied()
                .unwrap_or(0.0),
        }
    }

    fn reset(&mut self) {
        self.clear();
    }
}

/// Control updates happen every [`CTRL`] frames of a voice (re-exported for hosts and tests).
pub const CONTROL_FRAMES: u32 = CTRL;

#[cfg(test)]
mod tests;
