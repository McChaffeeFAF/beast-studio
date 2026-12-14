//! Controller-triggered zones (M3b/T3, owner decision 2): SFZ `on_loccN`/`on_hiccN` and
//! DecentSampler `onLoCCN`/`onHiCCN`, in the model `Zone::cc_trigger`.
//!
//! A zone starts when its controller **moves into** `lo..=hi` from outside it (a value
//! inside the range that stays inside it does not start it again). It plays at its root key,
//! with the last note's velocity (full velocity before any note), as a one-shot: no note releases it, so a looping zone plays its sample
//! once and a non-looping one plays to its end (as a release-trigger zone does); an
//! all-notes-off stops it. Its other conditions (velocity range, articulation, controller
//! conditions, round robin) apply as for a note. The controller's value is the sampler's own
//! controller state, so lanes, live controllers and a lane chase after a seek all trigger it.

use crate::HausSampler;
use ph_core::ZoneTrigger;

/// Note ids of controller-triggered voices: their own range, below the engine's sequenced
/// ids (`0x4000_0000`) and far above preview ids.
pub(crate) const CC_NOTE_BASE: u32 = 0x3000_0000;

impl HausSampler {
    /// Starts the zones `controller` triggers by moving from `before` to `value`. Real-time.
    pub(crate) fn cc_triggers(&mut self, controller: u8, before: f32, value: f32) {
        let plan = self.plan.clone();
        let velocity = self.last_velocity;
        for &zi in &plan.cc_zones {
            let z = &plan.zones[zi as usize];
            let Some(t) = &z.cc_trigger else {
                continue;
            };
            let inside = |v: f32| (t.lo..=t.hi).contains(&v);
            if t.controller == controller && inside(value) && !inside(before) {
                self.start_zones(
                    Some(zi),
                    CC_NOTE_BASE | zi,
                    z.root_key,
                    velocity,
                    0.0,
                    0.0,
                    ZoneTrigger::Release,
                    0.0,
                    false,
                );
            }
        }
    }
}
