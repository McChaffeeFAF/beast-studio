//! What a script's actions do to the sound (M3b/T3), and the events a scripted sampler sends
//! its script besides notes.
//!
//! - **Per note:** `Tune`, `Volume` and `Pan` actions change every voice of the note (by
//!   note id): semitones, decibels and pan offsets on top of everything else, applied at the
//!   voice's next control update (every [`crate::render::CTRL`] frames, ramped like any gain
//!   change). A note-on action's `volume` starts the note's voices at that offset.
//! - **Per group and zone:** `GroupParam` and `ZoneParam` with `gain` (linear), `volume`
//!   (dB), `pan` and `tune` (semitones) are offsets on top of the model's values, for every
//!   voice of the group or zone, sounding or new. A group's `cutoff` (Hz) and `resonance`
//!   (dB) replace its filter's (over the saved value and any control binding) and follow
//!   sounding notes; `attack` and `release` (seconds) replace its amplitude envelope's stage
//!   for notes that start after the call, like an envelope binding (M3b/T2). Zones have no
//!   filter or envelope of their own, so those four do nothing on a zone; neither does a
//!   filter param on a group without a filter.
//! - **Controls:** a `Control` action moves the control (its bindings follow, as for a moved
//!   knob). The script is not told about its own moves.
//! - **Control changed:** a control moved by its parameter (a project edit, automation) or by
//!   its learned controller is sent to the script as a `Control` event on the one-block path
//!   (like live input).
//!
//! The offsets stay until the instance resets (stop, seek, play start: [`HausSampler::script_clear`]);
//! the script then starts afresh and its `on_init` runs again.

use crate::script::{EngineParam, NoteId, ScriptAction};
use crate::voice::Voice;
use crate::{HausSampler, render::Controls};

/// Offsets a script set: on a note's voices, a group or a zone.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ScriptMods {
    /// Linear gain (groups and zones; 1 = as is).
    pub gain: f32,
    /// Decibels.
    pub db: f32,
    pub pan: f32,
    /// Semitones.
    pub tune: f32,
    /// Groups only: filter cutoff (Hz) and resonance (dB), amplitude envelope attack and
    /// release (seconds); `None` = not set by the script.
    pub cutoff: Option<f32>,
    pub resonance: Option<f32>,
    pub attack: Option<f32>,
    pub release: Option<f32>,
}

impl Default for ScriptMods {
    fn default() -> Self {
        ScriptMods {
            gain: 1.0,
            db: 0.0,
            pan: 0.0,
            tune: 0.0,
            cutoff: None,
            resonance: None,
            attack: None,
            release: None,
        }
    }
}

impl ScriptMods {
    fn set(&mut self, param: EngineParam, value: f32) {
        match param {
            EngineParam::Gain => self.gain = value.clamp(0.0, 16.0),
            EngineParam::Volume => self.db = value.clamp(-144.0, 24.0),
            EngineParam::Pan => self.pan = value.clamp(-1.0, 1.0),
            EngineParam::Tune => self.tune = value.clamp(-120.0, 120.0),
            // the ranges of the matching control bindings (M3b/T2)
            EngineParam::Cutoff => self.cutoff = Some(value.clamp(10.0, 22_000.0)),
            EngineParam::Resonance => self.resonance = Some(value.clamp(0.0, 40.0)),
            EngineParam::Attack => self.attack = Some(value.clamp(0.0, 60.0)),
            EngineParam::Release => self.release = Some(value.clamp(0.0, 60.0)),
        }
    }
}

/// The script offsets on voice `v`: its note's, its group's and its zone's, combined as
/// (linear gain, pan, semitones). `(1, 0, 0)` without a script.
#[inline]
pub(crate) fn offsets(v: &Voice, ctl: &Controls) -> (f32, f32, f64) {
    if ctl.script_group.is_empty() {
        return (1.0, 0.0, 0.0);
    }
    let g = ctl.script_group.get(v.group).copied().unwrap_or_default();
    let z = ctl.script_zone.get(v.zone).copied().unwrap_or_default();
    let n = v.script;
    let db = n.db + g.db + z.db;
    let mut gain = g.gain * z.gain;
    if db != 0.0 {
        gain *= 10f32.powf(db / 20.0);
    }
    (
        gain,
        n.pan + g.pan + z.pan,
        (n.tune + g.tune + z.tune) as f64,
    )
}

impl HausSampler {
    /// Sizes the group and zone offsets for a scripted instance. Off the audio thread
    /// (`activate`).
    pub(crate) fn script_activate(&mut self) {
        if self.script.is_some() {
            self.ctl.script_group =
                vec![ScriptMods::default(); self.plan.groups.len()].into_boxed_slice();
            self.ctl.script_zone =
                vec![ScriptMods::default(); self.plan.zones.len()].into_boxed_slice();
            if let Some(sc) = self.script.as_deref_mut() {
                // a new instance may start from earlier values (M3b/T7): the first block
                // tells it of the controls that moved since
                sc.controls = match sc.baseline.take() {
                    Some(told) => told,
                    None => self.controls.iter().map(|v| *v as f32).collect(),
                };
            }
        }
    }

    /// A reset (stop, seek, play start): what the script changed in the sampler goes with
    /// its state (M3b/T3): group and zone offsets back to none, controls the script moved back
    /// to the values the engine set. The script hears nothing of it (it starts afresh).
    /// Real-time.
    pub(crate) fn script_clear(&mut self) {
        if self.script.is_none() {
            return;
        }
        self.ctl.script_group.fill(ScriptMods::default());
        self.ctl.script_zone.fill(ScriptMods::default());
        let mut moved = false;
        for (v, p) in self.controls.iter_mut().zip(self.param_controls.iter()) {
            if v != p {
                *v = *p;
                moved = true;
            }
        }
        if moved {
            self.sync_params();
            self.apply_fx_now();
        }
        if let Some(sc) = self.script.as_deref_mut() {
            for (t, v) in sc.controls.iter_mut().zip(self.controls.iter()) {
                *t = *v as f32;
            }
        }
    }

    /// Applies one of the script's actions other than a note-on or note-off. Real-time.
    pub(crate) fn apply_script(&mut self, a: ScriptAction) {
        match a {
            ScriptAction::Tune {
                id,
                semitones,
                relative,
            } => self.note_mods(id, |m| {
                m.tune = if relative {
                    m.tune + semitones
                } else {
                    semitones
                }
                .clamp(-120.0, 120.0)
            }),
            ScriptAction::Volume { id, db, relative } => self.note_mods(id, |m| {
                m.db = if relative { m.db + db } else { db }.clamp(-144.0, 24.0)
            }),
            ScriptAction::Pan { id, pan, relative } => self.note_mods(id, |m| {
                m.pan = if relative { m.pan + pan } else { pan }.clamp(-2.0, 2.0)
            }),
            ScriptAction::GroupParam {
                group,
                param,
                value,
            } => {
                if let Some(i) = self.plan.groups.iter().position(|g| g.id.0 == group)
                    && let Some(m) = self.ctl.script_group.get_mut(i)
                {
                    m.set(param, value);
                }
            }
            ScriptAction::ZoneParam { zone, param, value } => {
                if let Some(i) = self.plan.zones.iter().position(|z| z.id.0 == zone)
                    && let Some(m) = self.ctl.script_zone.get_mut(i)
                {
                    m.set(param, value);
                }
            }
            ScriptAction::Control { control, value } => {
                if let Some(i) = self
                    .plan
                    .controls
                    .iter()
                    .position(|c| c.control.id.0 == control)
                {
                    self.set_control(i, value as f64);
                    // the script's own move is not news to it
                    let now = self.controls.get(i).copied().unwrap_or_default() as f32;
                    if let Some(sc) = self.script.as_deref_mut()
                        && let Some(c) = sc.controls.get_mut(i)
                    {
                        *c = now;
                    }
                }
            }
            ScriptAction::NoteOn { .. } | ScriptAction::NoteOff { .. } => {}
        }
    }

    fn note_mods(&mut self, id: NoteId, f: impl Fn(&mut ScriptMods)) {
        for v in self
            .pool
            .voices
            .iter_mut()
            .filter(|v| v.active && v.note_id == id)
        {
            f(&mut v.script);
        }
    }
}

/// The control moves in one of a block's events (a control's parameter, or its learned
/// controller) that the script should hear about: calls `tell(control id, value)` for each
/// control whose value differs from what the script was last told (`last`, by control index),
/// and updates `last`. `fixed` is the number of the sampler's own parameters before the
/// `ctl.<id>` ones. Real-time.
pub(crate) fn control_news(
    plan: &crate::plan::Plan,
    fixed: usize,
    last: &mut [f32],
    e: &ph_node::Event,
    mut tell: impl FnMut(u32, f32),
) {
    let mut news = |i: usize, value: f32| {
        if let (Some(c), Some(l)) = (plan.controls.get(i), last.get_mut(i))
            && *l != value
        {
            *l = value;
            tell(c.control.id.0, value);
        }
    };
    match e.kind {
        ph_node::EventKind::Param { id, value } if id.0 as usize >= fixed => {
            let i = id.0 as usize - fixed;
            if let Some(c) = plan.controls.get(i) {
                news(i, c.control.snap(value as f32));
            }
        }
        ph_node::EventKind::Cc { controller, value } => {
            for (i, c) in plan.controls.iter().enumerate() {
                if c.control.cc == Some(controller) {
                    news(i, c.control.from_normalised(value));
                }
            }
        }
        _ => {}
    }
}
