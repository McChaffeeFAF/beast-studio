//! What a script may know about its instrument (M3b/T5; moved here by M3b/T6 so the engine
//! and the commands that build controls from a KSP script's widgets share one builder), and
//! the persistent values in their model and script forms.

use std::collections::BTreeMap;

/// What a script may know about its instrument (M3b/T5): groups, zones and controls in
/// model order, and the saved persistent values.
pub fn script_info(inst: &ph_core::HausInstrument) -> crate::script::InstrumentInfo {
    use crate::script::{ControlInfo, GroupInfo, InstrumentInfo, ZoneInfo};
    let group_index: BTreeMap<ph_core::GroupId, usize> = inst
        .groups
        .keys()
        .enumerate()
        .map(|(i, g)| (*g, i))
        .collect();
    InstrumentInfo {
        groups: inst
            .groups
            .values()
            .map(|g| {
                let mut modulators = Vec::new();
                // the names a native file gives its modulators (haus-instrument.md §4.10)
                if let Some(n) = g.extra.get("ksp.amp_env") {
                    modulators.push((n.clone(), 0));
                }
                if let Some(n) = g.extra.get("ksp.filter_env")
                    && g.filter_env.is_some()
                {
                    modulators.push((n.clone(), 1));
                }
                GroupInfo {
                    id: g.id.0,
                    name: g.name.clone(),
                    volume_db: g.volume_db,
                    filter: g.filter.as_ref().map(|f| (f.cutoff, f.resonance)),
                    attack: g.amp_env.attack,
                    release: g.amp_env.release,
                    modulators,
                }
            })
            .collect(),
        zones: inst
            .zones
            .values()
            .map(|z| ZoneInfo {
                id: z.id.0,
                group: group_index.get(&z.group).copied().unwrap_or(0),
                keys: (z.keys.lo, z.keys.hi),
                velocity: (z.velocity.lo, z.velocity.hi),
                volume_db: z.volume_db,
                pan: z.pan,
            })
            .collect(),
        controls: inst
            .controls
            .values()
            .map(|c| ControlInfo {
                id: c.id.0,
                name: c.name.clone(),
                min: c.min,
                max: c.max,
                value: c.value,
            })
            .collect(),
        persistent: inst
            .script
            .as_ref()
            .map(|s| {
                s.persistent
                    .iter()
                    .filter_map(|(k, v)| persistent_value(v).map(|v| (k.clone(), v)))
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// A persistent value the script reported, in the model's form (the inverse of
/// [`persistent_value`]; a non-finite real is saved as 0).
pub fn persistent_json(v: &crate::script::PersistentValue) -> serde_json::Value {
    use crate::script::PersistentValue as P;
    match v {
        P::Int(i) => serde_json::Value::from(*i),
        P::Real(r) => serde_json::Number::from_f64(*r).map_or(0.into(), serde_json::Value::Number),
        P::Text(s) => serde_json::Value::from(s.clone()),
        P::List(l) => serde_json::Value::Array(l.iter().map(persistent_json).collect()),
    }
}

/// A saved persistent value in its plain-data form (numbers, strings, booleans as 0/1, lists).
pub fn persistent_value(v: &serde_json::Value) -> Option<crate::script::PersistentValue> {
    use crate::script::PersistentValue as P;
    Some(match v {
        serde_json::Value::Bool(b) => P::Int(*b as i64),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => P::Int(i),
            None => P::Real(n.as_f64()?),
        },
        serde_json::Value::String(s) => P::Text(s.clone()),
        serde_json::Value::Array(a) => P::List(a.iter().filter_map(persistent_value).collect()),
        _ => return None,
    })
}
