//! Instrument controls as the sampler plays them (M3b/T2).
//!
//! A control's [`ControlBinding`]s are compiled into [`PlanBind`]s: the target resolved to
//! plan indices (an instrument binding to a group parameter becomes one per group), the
//! mapping kept as the model's. When a control moves (a parameter, automation, its
//! controller), [`Live::compute`] works out every bound value again from all the controls:
//!
//! - `gain` bindings (and LFO `depth` bindings) multiply;
//! - every other parameter takes the value of the last binding to it, in control order and
//!   then binding order;
//! - volume, pan, tune, fine, cutoff, resonance, the filter envelope depth and LFO rates and
//!   depths follow the control while notes sound (they are read at each control update of a
//!   voice, every [`crate::CONTROL_FRAMES`] frames of it);
//! - envelope stages apply to notes that start after the move (a sounding note keeps the
//!   envelope it started with);
//! - effect parameters reach the group's insert chain as parameter events at the frame of
//!   the move, so the chain sees them sample-accurately.
//!
//! Instruments without bindings keep every table empty, so nothing here touches their sound.
//! Real-time: [`Live::compute`] does not allocate.

use crate::plan::{MAX_LFOS, PlanGroup, PlanZone};
use ph_core::{BindParam, BindingTarget, ControlBinding, Envelope, HausInstrument, LfoParam};

/// What one binding moves, in plan indices.
#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    /// An instrument setting (`gain`, `volume`, `pan`, `tune`, `fine`).
    Inst(BindParam),
    /// A group parameter (index into [`crate::Plan::groups`]).
    Group(usize, BindParam),
    /// A zone parameter (index into [`crate::Plan::zones`]): `gain`, `volume`, `pan`,
    /// `tune`, `fine`.
    Zone(usize, BindParam),
    /// A group's LFO.
    Lfo(usize, usize, LfoParam),
    /// A slot of a group's insert chain (`slot` is the model's index in `Group::effects`).
    Effect {
        group: usize,
        slot: usize,
        param: String,
    },
}

/// One binding of a control, ready for the audio thread.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanBind {
    pub slot: Slot,
    pub map: ControlBinding,
}

/// An instrument control as the sampler plays it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanControl {
    pub control: ph_core::Control,
    pub binds: Vec<PlanBind>,
}

/// A voice-level target's saved values: linear gain, pan, tune (semitones), fine (cents).
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct VoiceBase {
    pub gain: f32,
    pub pan: f32,
    pub tune: f32,
    pub fine: f32,
}

/// The saved values bindings move away from.
#[derive(Clone, Debug, Default)]
pub struct BindPlan {
    pub inst: Option<VoiceBase>,
    /// Per plan group (empty when no binding reaches a group).
    pub groups: Vec<VoiceBase>,
    /// Per plan zone (empty when no binding reaches a zone).
    pub zones: Vec<VoiceBase>,
    /// Per plan group, its saved envelopes (empty when no binding moves an envelope).
    pub envs: Vec<(Envelope, Option<Envelope>)>,
}

fn db(v: f32) -> f32 {
    10f32.powf(v / 20.0)
}

/// Compiles an instrument's controls against its plan groups and zones.
pub fn compile(
    inst: &HausInstrument,
    groups: &[PlanGroup],
    zones: &[PlanZone],
) -> (Vec<PlanControl>, BindPlan) {
    let gidx = |g| groups.iter().position(|x| x.id == g);
    let zidx = |z| zones.iter().position(|x| x.id == z);
    let mut controls = Vec::new();
    for c in inst.controls.values() {
        let mut binds = Vec::new();
        for b in &c.bindings {
            let mut push = |slot| {
                binds.push(PlanBind {
                    slot,
                    map: b.clone(),
                })
            };
            match &b.target {
                BindingTarget::Instrument { param } if param.is_voice_level() => {
                    push(Slot::Inst(*param))
                }
                BindingTarget::Instrument { param } => {
                    for g in 0..groups.len() {
                        push(Slot::Group(g, *param));
                    }
                }
                BindingTarget::Group { group, param } => {
                    if let Some(g) = gidx(*group) {
                        push(Slot::Group(g, *param));
                    }
                }
                BindingTarget::Zone { zone, param } if param.is_voice_level() => {
                    if let Some(z) = zidx(*zone) {
                        push(Slot::Zone(z, *param));
                    }
                }
                BindingTarget::Lfo { group, lfo, param } => {
                    if let Some(g) = gidx(*group)
                        && (*lfo as usize) < groups[g].lfos.len()
                    {
                        push(Slot::Lfo(g, *lfo as usize, *param));
                    }
                }
                BindingTarget::Effect { group, slot, param } => {
                    if let Some(g) = gidx(*group) {
                        push(Slot::Effect {
                            group: g,
                            slot: *slot as usize,
                            param: param.clone(),
                        });
                    }
                }
                // zone filter/envelope params are refused by the model; script variables
                // are the script host's (M3b/T3)
                _ => {}
            }
        }
        controls.push(PlanControl {
            control: c.clone(),
            binds,
        });
    }
    let all = || controls.iter().flat_map(|c: &PlanControl| &c.binds);
    let s = &inst.settings;
    let mut plan = BindPlan::default();
    if all().any(|b| matches!(b.slot, Slot::Inst(_))) {
        plan.inst = Some(VoiceBase {
            gain: db(s.volume_db),
            pan: s.pan,
            tune: s.transpose as f32,
            fine: s.tune_cents,
        });
    }
    if all().any(|b| matches!(b.slot, Slot::Group(..) | Slot::Lfo(..))) {
        plan.groups = groups
            .iter()
            .map(|g| VoiceBase {
                gain: g.gain,
                ..VoiceBase::default()
            })
            .collect();
    }
    if all().any(|b| matches!(b.slot, Slot::Zone(..))) {
        plan.zones = zones
            .iter()
            .map(|z| {
                let m = &inst.zones[&z.id];
                VoiceBase {
                    gain: z.gain,
                    pan: z.pan,
                    tune: m.tune as f32,
                    fine: m.fine,
                }
            })
            .collect();
    }
    if all().any(|b| matches!(b.slot, Slot::Group(_, p) if env_stage(p).is_some())) {
        plan.envs = groups
            .iter()
            .map(|g| (g.amp_env.clone(), g.filter_env.clone()))
            .collect();
    }
    (controls, plan)
}

/// `(filter envelope?, stage)` for an envelope parameter: stages 0..6 are delay, attack,
/// hold, decay, sustain, release.
fn env_stage(p: BindParam) -> Option<(bool, usize)> {
    use BindParam::*;
    Some(match p {
        Delay => (false, 0),
        Attack => (false, 1),
        Hold => (false, 2),
        Decay => (false, 3),
        Sustain => (false, 4),
        Release => (false, 5),
        FilterDelay => (true, 0),
        FilterAttack => (true, 1),
        FilterHold => (true, 2),
        FilterDecay => (true, 3),
        FilterSustain => (true, 4),
        FilterRelease => (true, 5),
        _ => return None,
    })
}

/// What bindings do to one voice-level target now: a gain factor, a pan offset and a pitch
/// offset (semitones) on top of the saved values.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VoiceLive {
    pub gain: f32,
    pub pan: f32,
    pub pitch: f64,
}

impl Default for VoiceLive {
    fn default() -> Self {
        Self {
            gain: 1.0,
            pan: 0.0,
            pitch: 0.0,
        }
    }
}

/// What bindings do to one group now.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GroupLive {
    pub voice: VoiceLive,
    /// Filter cutoff (Hz), resonance (dB) and envelope depth (cents) in place of the saved
    /// ones.
    pub cutoff: Option<f32>,
    pub resonance: Option<f32>,
    pub env_depth: Option<f32>,
    /// LFO rates (Hz) in place of the saved ones, and factors on their routes' depths.
    pub lfo_rate: [Option<f32>; MAX_LFOS],
    pub lfo_depth: [f32; MAX_LFOS],
}

impl Default for GroupLive {
    fn default() -> Self {
        Self {
            voice: VoiceLive::default(),
            cutoff: None,
            resonance: None,
            env_depth: None,
            lfo_rate: [None; MAX_LFOS],
            lfo_depth: [1.0; MAX_LFOS],
        }
    }
}

/// A voice-level target while bindings are summed.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Acc {
    gain: f32,
    volume: Option<f32>,
    pan: Option<f32>,
    tune: Option<f32>,
    fine: Option<f32>,
}

impl Default for Acc {
    fn default() -> Self {
        Self {
            gain: 1.0,
            volume: None,
            pan: None,
            tune: None,
            fine: None,
        }
    }
}

impl Acc {
    fn set(&mut self, p: BindParam, y: f32) {
        match p {
            BindParam::Gain => self.gain *= y.max(0.0),
            BindParam::Volume => self.volume = Some(y.clamp(-144.0, 24.0)),
            BindParam::Pan => self.pan = Some(y.clamp(-1.0, 1.0)),
            BindParam::Tune => self.tune = Some(y.clamp(-48.0, 48.0)),
            BindParam::Fine => self.fine = Some(y.clamp(-100.0, 100.0)),
            _ => {}
        }
    }

    fn finish(&self, base: &VoiceBase) -> VoiceLive {
        let mut gain = self.gain;
        if let Some(v) = self.volume {
            gain *= db(v) / base.gain.max(1e-30);
        }
        let tune =
            self.tune.unwrap_or(base.tune) as f64 + self.fine.unwrap_or(base.fine) as f64 / 100.0;
        VoiceLive {
            gain,
            pan: self.pan.map_or(0.0, |p| p - base.pan),
            pitch: tune - (base.tune as f64 + base.fine as f64 / 100.0),
        }
    }
}

/// The bound state the voices read ([`crate::render::Controls::bound`]). Sized when the
/// sampler is made; empty tables mean nothing is bound there.
#[derive(Clone, Debug, Default)]
pub struct Live {
    /// The instrument's own settings (neutral when nothing binds them).
    pub inst: VoiceLive,
    pub groups: Box<[GroupLive]>,
    pub zones: Box<[VoiceLive]>,
    /// Per group, the envelopes new notes start with (empty when none is bound).
    pub envs: Box<[(Envelope, Option<Envelope>)]>,
    acc_groups: Box<[Acc]>,
    acc_zones: Box<[Acc]>,
}

impl Live {
    /// Neutral state sized for `plan`. Off the audio thread.
    pub fn new(plan: &BindPlan) -> Self {
        Self {
            inst: VoiceLive::default(),
            groups: vec![GroupLive::default(); plan.groups.len()].into_boxed_slice(),
            zones: vec![VoiceLive::default(); plan.zones.len()].into_boxed_slice(),
            envs: plan.envs.clone().into_boxed_slice(),
            acc_groups: vec![Acc::default(); plan.groups.len()].into_boxed_slice(),
            acc_zones: vec![Acc::default(); plan.zones.len()].into_boxed_slice(),
        }
    }

    /// True when something reaches the voices (a group or zone table, or the instrument).
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.zones.is_empty() && self.inst == VoiceLive::default()
    }

    /// Works out every bound value from the controls' values (`values[i]` is control `i`'s).
    /// Real-time: no allocation.
    pub fn compute(&mut self, controls: &[PlanControl], values: &[f64], base: &BindPlan) {
        let mut inst = Acc::default();
        self.acc_groups.fill(Acc::default());
        self.acc_zones.fill(Acc::default());
        for g in self.groups.iter_mut() {
            *g = GroupLive::default();
        }
        for (g, (amp, fenv)) in self.envs.iter_mut().enumerate() {
            *amp = base.envs[g].0.clone();
            *fenv = base.envs[g].1.clone();
        }
        for (c, v) in controls.iter().zip(values) {
            let x = c.control.normalised(*v as f32);
            for b in &c.binds {
                let y = b.map.map_normalised(x);
                match b.slot {
                    Slot::Inst(p) => inst.set(p, y),
                    Slot::Zone(z, p) => {
                        if let Some(a) = self.acc_zones.get_mut(z) {
                            a.set(p, y)
                        }
                    }
                    Slot::Group(g, p) => {
                        if let Some(a) = self.acc_groups.get_mut(g) {
                            a.set(p, y);
                        }
                        let Some(live) = self.groups.get_mut(g) else {
                            continue;
                        };
                        match p {
                            BindParam::Cutoff => live.cutoff = Some(y.clamp(10.0, 22_000.0)),
                            BindParam::Resonance => live.resonance = Some(y.clamp(0.0, 40.0)),
                            BindParam::FilterEnvDepth => {
                                live.env_depth = Some(y.clamp(-9600.0, 9600.0))
                            }
                            p => {
                                if let (Some((filter, stage)), Some(e)) =
                                    (env_stage(p), self.envs.get_mut(g))
                                {
                                    let env = if filter { e.1.as_mut() } else { Some(&mut e.0) };
                                    if let Some(env) = env {
                                        set_stage(env, stage, y);
                                    }
                                }
                            }
                        }
                    }
                    Slot::Lfo(g, l, p) => {
                        if let Some(live) = self.groups.get_mut(g) {
                            match p {
                                LfoParam::Rate => live.lfo_rate[l] = Some(y.clamp(0.01, 100.0)),
                                LfoParam::Depth => live.lfo_depth[l] *= y,
                            }
                        }
                    }
                    Slot::Effect { .. } => {}
                }
            }
        }
        if let Some(b) = &base.inst {
            self.inst = inst.finish(b);
        }
        for (g, live) in self.groups.iter_mut().enumerate() {
            live.voice = self.acc_groups[g].finish(&base.groups[g]);
        }
        for (z, live) in self.zones.iter_mut().enumerate() {
            *live = self.acc_zones[z].finish(&base.zones[z]);
        }
    }
}

fn set_stage(e: &mut Envelope, stage: usize, y: f32) {
    let t = y.clamp(0.0, 60.0);
    match stage {
        0 => e.delay = t,
        1 => e.attack = t,
        2 => e.hold = t,
        3 => e.decay = t,
        4 => e.sustain = y.clamp(0.0, 1.0),
        _ => e.release = t,
    }
}

/// Warnings for bindings the sampler cannot play: a filter parameter on a group with no
/// filter, a filter-envelope stage on a group with no filter envelope, an LFO the group does
/// not have, an effect slot that is missing or bypassed.
pub fn warnings(inst: &HausInstrument) -> Vec<String> {
    let mut w = Vec::new();
    for c in inst.controls.values() {
        for b in &c.bindings {
            let why = match &b.target {
                BindingTarget::Group { group, param } => {
                    let Some(g) = inst.groups.get(group) else {
                        continue;
                    };
                    match param {
                        BindParam::Cutoff | BindParam::Resonance | BindParam::FilterEnvDepth
                            if g.filter.is_none() =>
                        {
                            Some(format!("group {group} has no filter"))
                        }
                        p if env_stage(*p).is_some_and(|(f, _)| f) && g.filter_env.is_none() => {
                            Some(format!("group {group} has no filter envelope"))
                        }
                        _ => None,
                    }
                }
                BindingTarget::Lfo { group, lfo, .. } => inst
                    .groups
                    .get(group)
                    .filter(|g| (*lfo as usize) >= g.lfos.len())
                    .map(|_| format!("group {group} has no LFO {lfo}")),
                BindingTarget::Effect { group, slot, .. } => {
                    inst.groups
                        .get(group)
                        .and_then(|g| match g.effects.get(*slot as usize) {
                            None => Some(format!("group {group} has no effect slot {slot}")),
                            Some(e) if e.bypass => {
                                Some(format!("group {group} effect {slot} is bypassed"))
                            }
                            _ => None,
                        })
                }
                _ => None,
            };
            if let Some(why) = why {
                w.push(format!(
                    "Beast Sampler: control {} binds a parameter that does not play ({why})",
                    c.name
                ));
            }
        }
    }
    w
}
