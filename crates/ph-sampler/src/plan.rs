//! The immutable real-time plan an instrument compiles to.
//!
//! Compiled off the audio thread from a [`HausInstrument`] and its [`SampleSet`]; read-only on
//! the audio thread. Zones and groups become dense arrays (indices instead of ids), and every
//! key gets the list of zones whose key range covers it, split by trigger, so a note-on looks
//! at only the zones of its key.

use crate::samples::SampleSet;
use ph_core::{
    ArticulationTrigger, CcCondition, Crossfade, CrossfadeSource, Envelope, Filter, GroupEffect,
    GroupId, HausInstrument, Lfo, LoopRelease, ModCurve, ModSource, ModTarget, Polyphony,
    RoundRobinMode, StealMode, ZoneId, ZoneTrigger,
};
use std::ops::Range;

/// A zone, ready for the audio thread.
#[derive(Clone, Debug)]
pub struct PlanZone {
    pub id: ZoneId,
    /// Index into [`Plan::groups`].
    pub group: usize,
    /// Index into the sample set; `None` = the sample failed to load (silent).
    pub sample: Option<usize>,
    pub vel_lo: u8,
    pub vel_hi: u8,
    pub root_key: u8,
    /// Semitones: zone tune + fine/100.
    pub transpose: f64,
    /// Linear gain of the zone volume.
    pub gain: f32,
    pub pan: f32,
    pub start: u64,
    /// One past the last frame (the file end when the zone has none).
    pub end: u64,
    pub looping: Option<PlanLoop>,
    pub reverse: bool,
    pub one_shot: bool,
    pub release_decay_db: f32,
    pub round_robin: Option<u32>,
    pub cc_conditions: Vec<CcCondition>,
    /// Velocity and controller crossfades (gain = the product of all of them).
    pub crossfades: Vec<Crossfade>,
    /// True when a crossfade follows a controller (its gain moves while the note plays).
    pub cc_crossfade: bool,
    /// The zone's trigger: `attack`, `release`, or the note conditions `first` (no other key
    /// held) and `legato` (another key held), M3b/T3.
    pub trigger: ZoneTrigger,
    /// Started by a controller instead of a note (M3b/T3; see [`Plan::cc_zones`]).
    pub cc_trigger: Option<ph_core::CcTrigger>,
}

/// A zone loop, clamped to the zone: `start..end` inside `zone.start..zone.end`, at least two
/// frames long; `crossfade` at most the loop length and at most `start` (the crossfade reads
/// the material before the loop).
#[derive(Clone, Debug)]
pub struct PlanLoop {
    pub start: u64,
    pub end: u64,
    pub crossfade: u64,
    pub ping_pong: bool,
    /// Plays forward to the end, then the loop backwards ([`ph_core::LoopMode::Backward`]).
    pub backward: bool,
    pub exit_on_release: bool,
}

/// A group, ready for the audio thread.
#[derive(Clone, Debug)]
pub struct PlanGroup {
    pub id: GroupId,
    pub gain: f32,
    pub voice_limit: Option<u32>,
    pub stealing: StealMode,
    pub polyphony: Polyphony,
    pub round_robin: RoundRobinMode,
    /// Round-robin cycle length: highest zone position + 1 (0 = no round robin).
    pub rr_len: u32,
    /// Output bus (0 = main).
    pub output: u32,
    /// Articulation indices (into [`Plan::articulations`]) it plays in; empty = all.
    pub articulations: Vec<usize>,
    pub amp_env: Envelope,
    pub filter_env: Option<Envelope>,
    pub filter: Option<Filter>,
    /// At most [`MAX_LFOS`].
    pub lfos: Vec<Lfo>,
    /// Glide seconds (mono and legato groups).
    pub portamento: f32,
    /// The modulation routes that apply to this group's voices, in matrix order.
    pub routes: Vec<PlanRoute>,
    /// The insert chain (built by the host: see [`crate::effects`]).
    pub effects: Vec<GroupEffect>,
}

/// LFOs per group.
pub const MAX_LFOS: usize = 4;

/// One modulation route as a voice applies it.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanRoute {
    pub source: ModSource,
    pub target: ModTarget,
    pub depth: f32,
    pub curve: ModCurve,
}

impl PlanRoute {
    /// True when the source is fixed for the whole note (known at note-on).
    pub fn is_static(&self) -> bool {
        matches!(
            self.source,
            ModSource::Velocity | ModSource::Key | ModSource::Random
        )
    }
}

/// An instrument control as the sampler plays it (M3b/T0: its group `gain` bindings; the
/// other binding kinds arrive with M3b/T2).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanControl {
    pub control: ph_core::Control,
    /// (group index, gain at the control's min, gain at its max).
    pub group_gain: Vec<(usize, f32, f32)>,
}

/// An articulation switch.
#[derive(Clone, Debug)]
pub struct PlanArticulation {
    pub trigger: ArticulationTrigger,
}

/// The compiled instrument.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The instrument's controls (M3b): parameters `ctl.<id>` of the node.
    pub controls: Vec<PlanControl>,
    pub zones: Vec<PlanZone>,
    pub groups: Vec<PlanGroup>,
    pub articulations: Vec<PlanArticulation>,
    /// Articulation active before any switch.
    pub default_articulation: usize,
    /// Controller values the instrument starts with.
    pub initial_cc: Vec<(u8, f32)>,
    /// Instrument gain (linear), pan, transpose (semitones incl. tune).
    pub gain: f32,
    pub pan: f32,
    pub transpose: f64,
    pub voice_limit: usize,
    /// Highest output bus used.
    pub max_output: u32,
    /// Pitch-bend range, semitones.
    pub bend_up: f32,
    pub bend_down: f32,
    /// True when a route reads [`ModSource::Random`] or an LFO is random (a note then draws
    /// one value from the node's RNG).
    pub uses_random: bool,
    /// Zones a controller starts (M3b/T3): indices into [`Plan::zones`].
    pub cc_zones: Vec<u32>,
    /// `attack[key]` / `release[key]`: a range of `lookup` holding zone indices.
    attack: Vec<Range<u32>>,
    release: Vec<Range<u32>>,
    lookup: Vec<u32>,
    /// Keys that are keyswitches (they select an articulation and make no sound).
    keyswitch: [Option<u8>; 128],
}

fn db(v: f32) -> f32 {
    10f32.powf(v / 20.0)
}

impl Plan {
    /// Compiles `inst` against its loaded samples. Off the audio thread (allocates).
    pub fn compile(inst: &HausInstrument, samples: &SampleSet) -> Plan {
        let group_ids: Vec<GroupId> = inst.groups.keys().copied().collect();
        let gidx = |g: GroupId| group_ids.iter().position(|x| *x == g);
        let art_ids: Vec<_> = inst.articulations.iter().map(|a| a.id).collect();
        let zones: Vec<PlanZone> = inst
            .zones
            .values()
            .filter_map(|z| {
                let group = gidx(z.group)?;
                let sample = samples.index.get(&z.id).copied();
                let file_end = sample.map_or(0, |s| samples.samples[s].frames);
                Some(PlanZone {
                    id: z.id,
                    group,
                    sample,
                    vel_lo: z.velocity.lo,
                    vel_hi: z.velocity.hi,
                    root_key: z.root_key,
                    transpose: z.tune as f64 + z.fine as f64 / 100.0,
                    gain: db(z.volume_db),
                    pan: z.pan,
                    start: z.start.min(file_end),
                    end: z.end.unwrap_or(file_end).min(file_end),
                    looping: z.looping.as_ref().and_then(|l| {
                        let zs = z.start.min(file_end);
                        let ze = z.end.unwrap_or(file_end).min(file_end);
                        let (start, end) = (l.start.max(zs), l.end.min(ze));
                        (end >= start + 2).then(|| PlanLoop {
                            start,
                            end,
                            crossfade: l.crossfade.min(end - start).min(start),
                            ping_pong: l.mode == ph_core::LoopMode::PingPong,
                            backward: l.mode == ph_core::LoopMode::Backward,
                            exit_on_release: l.on_release == LoopRelease::Exit,
                        })
                    }),
                    reverse: z.reverse,
                    one_shot: z.one_shot,
                    release_decay_db: z.release_decay_db,
                    round_robin: z.round_robin,
                    cc_conditions: z.cc_conditions.clone(),
                    crossfades: z.crossfades.clone(),
                    cc_crossfade: z
                        .crossfades
                        .iter()
                        .any(|c| matches!(c.source, CrossfadeSource::Cc { .. })),
                    trigger: z.trigger,
                    cc_trigger: z.cc_trigger.clone(),
                })
            })
            .collect();
        let groups: Vec<PlanGroup> = inst
            .groups
            .values()
            .enumerate()
            .map(|(gi, g)| PlanGroup {
                id: g.id,
                gain: db(g.volume_db),
                voice_limit: g.voice_limit,
                stealing: g.stealing,
                polyphony: g.polyphony,
                round_robin: g.round_robin,
                rr_len: zones
                    .iter()
                    .filter(|z| z.group == gi)
                    .filter_map(|z| z.round_robin.map(|r| r + 1))
                    .max()
                    .unwrap_or(0),
                output: g.output,
                articulations: g
                    .articulations
                    .iter()
                    .filter_map(|a| art_ids.iter().position(|x| x == a))
                    .collect(),
                amp_env: g.amp_env.clone(),
                filter_env: g.filter_env.clone(),
                filter: g.filter.clone(),
                lfos: g.lfos.iter().take(MAX_LFOS).cloned().collect(),
                portamento: g.portamento.clamp(0.0, 10.0),
                routes: inst
                    .modulation
                    .iter()
                    .filter(|r| r.group.is_none_or(|x| x == g.id))
                    // amplitude routes run from M3b/T2; see `interim_warnings`
                    .filter(|r| r.target != ModTarget::Amplitude)
                    .map(|r| PlanRoute {
                        source: r.source.clone(),
                        target: r.target,
                        depth: r.depth,
                        curve: r.curve,
                    })
                    .collect(),
                effects: g.effects.clone(),
            })
            .collect();
        // plan indices skip zones without a group, so map by id
        let pidx: std::collections::BTreeMap<ZoneId, u32> = zones
            .iter()
            .enumerate()
            .map(|(i, z)| (z.id, i as u32))
            .collect();
        let mut lookup = Vec::new();
        let mut table = |trigger: ZoneTrigger| -> Vec<Range<u32>> {
            (0..128u8)
                .map(|key| {
                    let from = lookup.len() as u32;
                    for z in inst.zones.values() {
                        // `first` and `legato` are attack zones with a condition (checked when
                        // the note starts); controller-triggered zones never start on a note
                        let t = match z.trigger {
                            ZoneTrigger::First | ZoneTrigger::Legato => ZoneTrigger::Attack,
                            t => t,
                        };
                        if t == trigger
                            && z.cc_trigger.is_none()
                            && z.keys.contains(key)
                            && let Some(i) = pidx.get(&z.id)
                        {
                            lookup.push(*i);
                        }
                    }
                    from..lookup.len() as u32
                })
                .collect()
        };
        let attack = table(ZoneTrigger::Attack);
        let release = table(ZoneTrigger::Release);
        let mut keyswitch = [None; 128];
        for (i, a) in inst.articulations.iter().enumerate() {
            if let ArticulationTrigger::Key { key } = a.trigger
                && (key as usize) < 128
            {
                keyswitch[key as usize] = Some(i as u8);
            }
        }
        let controls: Vec<PlanControl> = inst
            .controls
            .values()
            .map(|c| PlanControl {
                control: c.clone(),
                group_gain: c
                    .bindings
                    .iter()
                    .filter_map(|b| match b.target {
                        ph_core::BindingTarget::Group {
                            group,
                            param: ph_core::BindParam::Gain,
                        } => groups
                            .iter()
                            .position(|g| g.id == group)
                            .map(|gi| (gi, b.from, b.to)),
                        _ => None,
                    })
                    .collect(),
            })
            .collect();
        let cc_zones = zones
            .iter()
            .enumerate()
            .filter(|(_, z)| z.cc_trigger.is_some())
            .map(|(i, _)| i as u32)
            .collect();
        let s = &inst.settings;
        Plan {
            zones,
            groups,
            articulations: inst
                .articulations
                .iter()
                .map(|a| PlanArticulation {
                    trigger: a.trigger.clone(),
                })
                .collect(),
            default_articulation: s
                .default_articulation
                .and_then(|d| art_ids.iter().position(|x| *x == d))
                .unwrap_or(0),
            initial_cc: s
                .initial_cc
                .iter()
                .filter(|c| c.controller < 128)
                .map(|c| (c.controller, c.value.clamp(0.0, 1.0)))
                .collect(),
            gain: db(s.volume_db),
            pan: s.pan,
            transpose: s.transpose as f64 + s.tune_cents as f64 / 100.0,
            voice_limit: s.voice_limit.max(1) as usize,
            max_output: inst.max_output(),
            bend_up: s.bend_up.clamp(0.0, 48.0),
            bend_down: s.bend_down.clamp(0.0, 48.0),
            uses_random: inst
                .modulation
                .iter()
                .any(|r| r.source == ModSource::Random)
                || inst
                    .groups
                    .values()
                    .any(|g| g.lfos.iter().any(|l| l.shape == ph_core::LfoShape::Random)),
            cc_zones,
            attack,
            release,
            lookup,
            keyswitch,
            controls,
        }
    }

    /// Zone indices whose key range covers `key`, for `trigger`. Real-time.
    pub fn zones_for(&self, key: u8, trigger: ZoneTrigger) -> &[u32] {
        let table = match trigger {
            ZoneTrigger::Attack | ZoneTrigger::First | ZoneTrigger::Legato => &self.attack,
            ZoneTrigger::Release => &self.release,
        };
        match table.get(key as usize) {
            Some(r) => &self.lookup[r.start as usize..r.end as usize],
            None => &[],
        }
    }

    /// The articulation `key` selects, if it is a keyswitch. Real-time.
    pub fn keyswitch(&self, key: u8) -> Option<usize> {
        self.keyswitch
            .get(key as usize)
            .copied()
            .flatten()
            .map(usize::from)
    }

    /// True when group `g` plays in articulation `art`. Real-time.
    pub fn group_plays(&self, g: usize, art: usize) -> bool {
        let a = &self.groups[g].articulations;
        self.articulations.is_empty() || a.is_empty() || a.contains(&art)
    }
}

/// Warnings for model fields the engine does not play yet (M3b/T0 interim behaviour): the
/// `amplitude` route (M3b/T2) and control bindings other than a group `gain` (M3b/T2). The
/// `first`/`legato` triggers and controller-triggered zones play since M3b/T3.
pub fn interim_warnings(inst: &HausInstrument) -> Vec<String> {
    let mut w = Vec::new();
    let amp = inst
        .modulation
        .iter()
        .filter(|r| r.target == ModTarget::Amplitude)
        .count();
    if amp > 0 {
        w.push(format!(
            "Beast Sampler: {amp} amplitude route(s) are not played yet (M3b/T2)"
        ));
    }
    let other = inst
        .controls
        .values()
        .flat_map(|c| &c.bindings)
        .filter(|b| {
            !matches!(
                b.target,
                ph_core::BindingTarget::Group {
                    param: ph_core::BindParam::Gain,
                    ..
                } | ph_core::BindingTarget::Script { .. }
            )
        })
        .count();
    if other > 0 {
        w.push(format!(
            "Beast Sampler: {other} control binding(s) other than group gain do not move the sound yet (M3b/T2)"
        ));
    }
    w
}
