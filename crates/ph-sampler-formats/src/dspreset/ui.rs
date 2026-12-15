//! DecentSampler `<ui>` controls become instrument controls (M3b/T2, parity row F-DS-11).
//!
//! `labeled-knob` and `control` elements become knobs (sliders when their `style` is a
//! `linear_*` one), `menu` elements menus, `button` elements switches (two states) or menus
//! (one or three and more), with their labels, ranges, defaults and values. Their bindings
//! become control bindings ([`ControlBinding`]) where the parameter has a Beast Sampler
//! target ([`target`]); the rest are listed in the import report. A `<midi><cc>` whose
//! every binding targets what one control's bindings target moves that control
//! ([`Control::cc`]) instead of becoming a modulation route ([`cc_controls`]). The raw
//! `<ui>` stays in `extra["dspreset.ui"]` for skins (M3b/T4).

use super::xml::Element;
use super::{Fx, Notes, boolean, bound_groups, effect, num};
use ph_core::*;
use std::collections::BTreeMap;

/// Where each imported zone came from: its DecentSampler group, and how many slots of its
/// model group's chain come from that group's own `<effects>` and from its bus, before the
/// instrument's effects.
#[derive(Copy, Clone, Debug, Default)]
pub(super) struct ZoneOrigin {
    pub group: usize,
    pub group_fx: usize,
    pub bus_fx: usize,
}

/// The model slot (in a chain built by `super::chain`) of each `<effect>` of `e`, `None`
/// for one that adds no slot (a gain, a skipped effect).
pub(super) fn fx_slots(e: Option<&Element>) -> Vec<Option<usize>> {
    let mut scratch = Notes::default();
    let mut next = 0;
    let mut out = Vec::new();
    if let Some(e) = e {
        for x in e.children_named("effect") {
            out.push(match effect(x, &mut scratch) {
                Fx::Effect(_) => {
                    next += 1;
                    Some(next - 1)
                }
                Fx::Send(..) => {
                    next += 2;
                    Some(next - 2)
                }
                Fx::Gain(_) | Fx::None => None,
            });
        }
    }
    out
}

/// What the importer knows about the file to resolve bindings.
pub(super) struct Context<'a> {
    pub groups: &'a [&'a Element],
    pub groups_el: &'a Element,
    pub inst_fx: Vec<Option<usize>>,
    /// Per DecentSampler group, its own chain's slots.
    pub group_fx: Vec<Vec<Option<usize>>>,
    /// Per imported zone (by zone id).
    pub origins: Vec<ZoneOrigin>,
}

impl Context<'_> {
    /// The model groups DecentSampler group `gi` became, each with the offset of the
    /// instrument's effects in its chain.
    fn model_groups(&self, inst: &HausInstrument, gi: usize) -> Vec<(GroupId, usize)> {
        let mut out: Vec<(GroupId, usize)> = Vec::new();
        for z in inst.zones.values() {
            if let Some(o) = self.origins.get(z.id.0 as usize)
                && o.group == gi
                && !out.iter().any(|(g, _)| *g == z.group)
            {
                out.push((z.group, o.group_fx + o.bus_fx));
            }
        }
        out
    }

    /// Every model group with the offset of the instrument's effects in its chain.
    fn all_groups(&self, inst: &HausInstrument) -> Vec<(GroupId, usize)> {
        let mut out: Vec<(GroupId, usize)> = Vec::new();
        for z in inst.zones.values() {
            if let Some(o) = self.origins.get(z.id.0 as usize)
                && !out.iter().any(|(g, _)| *g == z.group)
            {
                out.push((z.group, o.group_fx + o.bus_fx));
            }
        }
        out
    }

    fn lin(e: &Element, names: &[&str], def: f64) -> f64 {
        names
            .iter()
            .find_map(|n| e.attr(n))
            .and_then(super::volume_db)
            .map_or(def, |db| 10f64.powf(db / 20.0))
    }

    fn val(e: &Element, names: &[&str]) -> f64 {
        names
            .iter()
            .find_map(|n| e.attr(n))
            .and_then(num)
            .unwrap_or(0.0)
    }
}

/// One binding's target and how a DecentSampler value converts to it: `value × scale +
/// offset`, clamped to `lo..=hi`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Target {
    pub target: BindingTarget,
    scale: f64,
    offset: f64,
    lo: f64,
    hi: f64,
}

impl Target {
    fn convert(&self, v: f64) -> f32 {
        (v * self.scale + self.offset).clamp(self.lo, self.hi) as f32
    }
}

fn env_param(p: &str) -> Option<(BindParam, f64)> {
    Some(match p {
        "ENV_ATTACK" => (BindParam::Attack, 10.0),
        "ENV_DELAY" => (BindParam::Delay, 10.0),
        "ENV_HOLD" => (BindParam::Hold, 10.0),
        "ENV_DECAY" => (BindParam::Decay, 25.0),
        "ENV_RELEASE" => (BindParam::Release, 25.0),
        "ENV_SUSTAIN" => (BindParam::Sustain, 1.0),
        _ => return None,
    })
}

/// The Beast Sampler targets of one `<binding>` (several when it reaches several groups),
/// or `None` when its parameter has none.
pub(super) fn target(b: &Element, cx: &Context, inst: &HausInstrument) -> Option<Vec<Target>> {
    let param = b.attr("parameter").unwrap_or("");
    let ty = b.attr("type").unwrap_or("");
    let level = b.attr("level").unwrap_or("");
    let t = |target, scale, offset, lo, hi| Target {
        target,
        scale,
        offset,
        lo,
        hi,
    };
    match (ty, level) {
        ("amp", "instrument") => {
            let ge = cx.groups_el;
            let tg = |param| BindingTarget::Instrument { param };
            Some(vec![match param {
                // linear gain over the saved global volume
                "AMP_VOLUME" => {
                    let v0 = Context::lin(ge, &["globalVolume", "volume"], 1.0).max(1e-9);
                    t(tg(BindParam::Gain), 1.0 / v0, 0.0, 0.0, 16.0 / v0)
                }
                // the saved global tuning and pan are in every zone already
                "GLOBAL_TUNING" => {
                    let t0 = Context::val(ge, &["globalTuning", "tuning"]);
                    t(tg(BindParam::Tune), 1.0, -t0, -48.0, 48.0)
                }
                "PAN" => {
                    let p0 = Context::val(ge, &["globalPan", "pan"]);
                    t(tg(BindParam::Pan), 0.01, -p0 / 100.0, -1.0, 1.0)
                }
                p => {
                    let (bp, max) = env_param(p)?;
                    t(tg(bp), 1.0, 0.0, 0.0, max.min(60.0))
                }
            }])
        }
        ("amp", "group") => {
            let ds = bound_groups(b, cx.groups)?;
            let mut out = Vec::new();
            for gi in ds {
                let g = cx.groups[gi];
                for (gid, _) in cx.model_groups(inst, gi) {
                    let tg = |param| BindingTarget::Group { group: gid, param };
                    out.push(match param {
                        "AMP_VOLUME" => {
                            let v0 = Context::lin(g, &["groupVolume", "volume"], 1.0).max(1e-9);
                            t(tg(BindParam::Gain), 1.0 / v0, 0.0, 0.0, 16.0 / v0)
                        }
                        // group tune and pan offsets on top of what the zones keep
                        "GROUP_TUNING" => {
                            let t0 = Context::val(g, &["groupTuning", "tuning"]);
                            t(tg(BindParam::Tune), 1.0, -t0, -48.0, 48.0)
                        }
                        "PAN" => {
                            let p0 = Context::val(g, &["groupPan", "pan"]);
                            t(tg(BindParam::Pan), 0.01, -p0 / 100.0, -1.0, 1.0)
                        }
                        p => {
                            let (bp, max) = env_param(p)?;
                            t(tg(bp), 1.0, 0.0, 0.0, max.min(60.0))
                        }
                    });
                }
            }
            (!out.is_empty()).then_some(out)
        }
        ("effect", "instrument" | "group") => {
            let (fx_param, scale, lo, hi) = match param {
                "FX_FILTER_FREQUENCY" => ("cutoff", 1.0, 20.0, 20_000.0),
                "FX_FILTER_RESONANCE" => ("resonance", 0.2, 0.0, 1.0),
                _ => return None,
            };
            let pos = b
                .attr("position")
                .or_else(|| b.attr("effectIndex"))
                .and_then(num)
                .unwrap_or(0.0);
            if pos < 0.0 {
                return None;
            }
            let pos = pos as usize;
            let mut out = Vec::new();
            let mut push = |gid: GroupId, slot: usize| {
                // the slot must be a filter in the model chain
                let ok = inst
                    .groups
                    .get(&gid)
                    .and_then(|g| g.effects.get(slot))
                    .is_some_and(|e| e.name == "filter");
                if ok {
                    out.push(t(
                        BindingTarget::Effect {
                            group: gid,
                            slot: slot as u32,
                            param: fx_param.into(),
                        },
                        scale,
                        0.0,
                        lo,
                        hi,
                    ));
                }
            };
            if level == "instrument" {
                let s = (*cx.inst_fx.get(pos)?)?;
                for (gid, off) in cx.all_groups(inst) {
                    push(gid, off + s);
                }
            } else {
                for gi in bound_groups(b, cx.groups)? {
                    if let Some(Some(s)) = cx.group_fx.get(gi).and_then(|m| m.get(pos)) {
                        for (gid, _) in cx.model_groups(inst, gi) {
                            push(gid, *s);
                        }
                    }
                }
            }
            (!out.is_empty()).then_some(out)
        }
        _ => None,
    }
}

/// True for a binding whose parameter [`target`] can map (whatever its group or slot).
fn mappable(b: &Element) -> bool {
    let p = b.attr("parameter").unwrap_or("");
    match b.attr("type").unwrap_or("") {
        "amp" => {
            matches!(p, "AMP_VOLUME" | "GLOBAL_TUNING" | "GROUP_TUNING" | "PAN")
                || env_param(p).is_some()
        }
        "effect" => matches!(p, "FX_FILTER_FREQUENCY" | "FX_FILTER_RESONANCE"),
        _ => false,
    }
}

/// The key two bindings share when they move the same parameter.
fn binding_key(b: &Element) -> (String, String, String, String, String) {
    let a = |n: &str| b.attr(n).unwrap_or("").to_string();
    let pos = b
        .attr("position")
        .or_else(|| b.attr("groupIndex"))
        .or_else(|| b.attr("effectIndex"))
        .unwrap_or("0")
        .to_string();
    (
        a("type"),
        a("level"),
        pos,
        a("parameter"),
        b.attr("groupTags")
            .or_else(|| b.attr("tags"))
            .unwrap_or("")
            .to_string(),
    )
}

/// The control elements of `<ui>`, in document order (tabs flattened).
fn ui_controls(ui: &Element) -> Vec<&Element> {
    let mut out = Vec::new();
    for tab in ui.children_named("tab") {
        for e in tab.elements() {
            if matches!(
                e.name.as_str(),
                "labeled-knob" | "control" | "menu" | "button"
            ) {
                out.push(e);
            }
        }
    }
    out
}

/// Every `<binding>` of a control element (inside its options or states too).
fn all_bindings(e: &Element) -> Vec<&Element> {
    let mut out: Vec<&Element> = e.children_named("binding").collect();
    for c in e.elements() {
        if matches!(c.name.as_str(), "option" | "state") {
            out.extend(c.children_named("binding"));
        }
    }
    out
}

/// The translation of a binding, for comparing a `<cc>`'s with a control's: two bindings
/// that move one parameter over the same output range sweep it the same way.
fn translation_key(b: &Element) -> [String; 5] {
    let a = |k: &str| b.attr(k).unwrap_or("").to_string();
    [
        b.attr("translation").unwrap_or("linear").to_string(),
        a("translationOutputMin"),
        a("translationOutputMax"),
        a("translationTable"),
        b.attr("translationReversed").unwrap_or("false").to_string(),
    ]
}

/// The UI control (index in [`ui_controls`]) a `<cc>` binding of `type="control"
/// level="ui" parameter="VALUE"` moves over its whole range: `position` (or `controlIndex`)
/// counts the UI's controls in document order [I], and a translation range, when given,
/// must be the control's own `minValue`..`maxValue`.
fn control_value_target(b: &Element, controls: &[&Element]) -> Option<usize> {
    if b.attr("type") != Some("control")
        || b.attr("level").is_some_and(|l| l != "ui")
        || !b
            .attr("parameter")
            .unwrap_or("VALUE")
            .eq_ignore_ascii_case("VALUE")
    {
        return None;
    }
    let k = b
        .attr("position")
        .or_else(|| b.attr("controlIndex"))
        .and_then(num)
        .filter(|k| *k >= 0.0)? as usize;
    let c = controls.get(k)?;
    let same = |attr: &str, own: &str| match (b.attr(attr).and_then(num), c.attr(own).and_then(num))
    {
        (None, _) => true,
        (Some(x), Some(y)) => (x - y).abs() < 1e-6,
        (Some(_), None) => false,
    };
    (b.attr("translation").unwrap_or("linear") == "linear"
        && b.attr("translationReversed").is_none_or(|r| r != "true")
        && same("translationOutputMin", "minValue")
        && same("translationOutputMax", "maxValue"))
    .then_some(k)
}

/// For each `<midi><cc>` (by its index among the `<cc>` elements), the UI control (by its
/// index in [`ui_controls`]) it moves: one whose bindings cover every binding of the `<cc>`
/// with the same translation, or the control its `type="control"` `VALUE` bindings name.
/// Any other `<cc>` stays a modulation route (or data), as before.
pub(super) fn cc_controls(root: &Element) -> BTreeMap<usize, usize> {
    let mut out = BTreeMap::new();
    let (Some(ui), Some(midi)) = (root.child("ui"), root.child("midi")) else {
        return out;
    };
    let elems = ui_controls(ui);
    let controls: Vec<Vec<_>> = elems
        .iter()
        .map(|c| {
            all_bindings(c)
                .iter()
                .map(|b| (binding_key(b), translation_key(b)))
                .collect()
        })
        .collect();
    for (k, cc) in midi.children_named("cc").enumerate() {
        let binds: Vec<&Element> = cc.children_named("binding").collect();
        if binds.is_empty() {
            continue;
        }
        // CC -> a control's VALUE
        let named: Vec<Option<usize>> = binds
            .iter()
            .map(|b| control_value_target(b, &elems))
            .collect();
        if let Some(Some(ci)) = named.first()
            && named.iter().all(|n| *n == Some(*ci))
        {
            out.insert(k, *ci);
            continue;
        }
        if !binds.iter().all(|b| mappable(b)) {
            continue;
        }
        let keys: Vec<_> = binds
            .iter()
            .map(|b| (binding_key(b), translation_key(b)))
            .collect();
        if let Some(ci) = controls
            .iter()
            .position(|c| keys.iter().all(|key| c.contains(key)))
        {
            out.insert(k, ci);
        }
    }
    out
}

/// A control name from a label: letters, digits and `_` (others become `_`), not starting
/// with a digit, at most 64 bytes, unique among `taken`.
fn identifier(label: &str, taken: &[String]) -> String {
    let mut s: String = label
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.is_empty() || s.as_bytes()[0].is_ascii_digit() {
        s.insert(0, 'c');
    }
    s.truncate(58);
    let mut name = s.clone();
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{s}_{n}");
        n += 1;
    }
    name
}

/// The translated value of a DecentSampler binding for a knob input `v`, or its table as
/// `(input, output)` pairs. `None` for a fixed value (the caller reads `translationValue`).
fn translation(b: &Element) -> Translation {
    match b.attr("translation").unwrap_or("linear") {
        "fixed_value" => Translation::Fixed(
            b.attr("translationValue")
                .and_then(|v| num(v).or_else(|| boolean(v).map(|x| x as u8 as f64)))
                .unwrap_or(0.0),
        ),
        "table" => {
            let pts: Vec<(f64, f64)> = b
                .attr("translationTable")
                .unwrap_or("0,0;1,1")
                .split(';')
                .filter_map(|p| {
                    let (a, c) = p.split_once(',')?;
                    Some((num(a.trim())?, num(c.trim())?))
                })
                .collect();
            if pts.len() >= 2 {
                Translation::Table(pts)
            } else {
                Translation::Linear(0.0, 1.0)
            }
        }
        _ => {
            let lo = b.attr("translationOutputMin").and_then(num).unwrap_or(0.0);
            let hi = b.attr("translationOutputMax").and_then(num).unwrap_or(1.0);
            if b.attr("translationReversed").and_then(boolean) == Some(true) {
                Translation::Linear(hi, lo)
            } else {
                Translation::Linear(lo, hi)
            }
        }
    }
}

enum Translation {
    Linear(f64, f64),
    Table(Vec<(f64, f64)>),
    Fixed(f64),
}

/// Turns `<ui>` into controls on `inst` (bindings resolved through `cx`), learns the CCs
/// that [`cc_controls`] matched, and reports what has no target. Returns, per control
/// element of `<ui>` in document order, the name of the control it became (`None` when it
/// was skipped), for the skin (M3b/T4).
pub(super) fn controls_from_ui(
    root: &Element,
    cx: &Context,
    inst: &mut HausInstrument,
    notes: &mut Notes,
) -> Vec<Option<String>> {
    let Some(ui) = root.child("ui") else {
        return Vec::new();
    };
    let ccs = cc_controls(root);
    let cc_numbers: Vec<Option<u8>> = root
        .child("midi")
        .map(|m| {
            m.children_named("cc")
                .map(|c| {
                    c.attr("number")
                        .and_then(num)
                        .filter(|n| (0.0..=127.0).contains(n))
                        .map(|n| n as u8)
                })
                .collect()
        })
        .unwrap_or_default();
    let mut names: Vec<String> = Vec::new();
    let mut made = Vec::new();
    for (ci, e) in ui_controls(ui).into_iter().enumerate() {
        let label = e
            .attr("label")
            .or_else(|| e.attr("parameterName"))
            .or_else(|| e.attr("name"))
            .unwrap_or(&e.name)
            .trim()
            .to_string();
        let name = identifier(&label, &names);
        names.push(name.clone());
        let mut c = match e.name.as_str() {
            "menu" | "button" => {
                let item = if e.name == "menu" { "option" } else { "state" };
                let items: Vec<&Element> = e.children_named(item).collect();
                let labels: Vec<String> = items
                    .iter()
                    .enumerate()
                    .map(|(i, o)| {
                        o.attr("name")
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("{}", i + 1))
                    })
                    .collect();
                let n = labels.len().max(1);
                let kind = if e.name == "button" && n == 2 {
                    ControlKind::Switch
                } else {
                    ControlKind::Menu
                };
                let mut c = Control::new(&name, kind, 0.0, (n - 1) as f32);
                c.display.labels = if labels.is_empty() {
                    vec![label.clone()]
                } else {
                    labels
                };
                if kind == ControlKind::Switch {
                    c.display.labels.clear();
                }
                // menus count options from 1 (0 = none); buttons count states from 0
                let raw = e.attr("value").and_then(num).unwrap_or(0.0);
                let idx = if e.name == "menu" { raw - 1.0 } else { raw };
                c.value = (idx.round().max(0.0) as f32).min((n - 1) as f32);
                c.default = c.value;
                stepped_bindings(&mut c, &items, cx, inst, notes, &label);
                c
            }
            _ => {
                let style = e.attr("style").unwrap_or("");
                let kind = if style.starts_with("linear") {
                    ControlKind::Slider
                } else {
                    ControlKind::Knob
                };
                let mut lo = e.attr("minValue").and_then(num).unwrap_or(0.0);
                let mut hi = e.attr("maxValue").and_then(num).unwrap_or(1.0);
                if lo > hi {
                    std::mem::swap(&mut lo, &mut hi);
                }
                let mut c = Control::new(&name, kind, lo as f32, hi as f32);
                if e.attr("valueType") == Some("integer") && hi > lo && hi - lo < 1e6 {
                    c.display.steps = Some((hi - lo).round() as u32 + 1);
                }
                let value = e.attr("value").and_then(num).unwrap_or(lo).clamp(lo, hi);
                c.value = c.snap(value as f32);
                c.default = c.snap(
                    e.attr("defaultValue")
                        .and_then(num)
                        .unwrap_or(value)
                        .clamp(lo, hi) as f32,
                );
                knob_bindings(&mut c, e, cx, inst, notes, &label, (lo, hi));
                c
            }
        };
        if label != name {
            c.label = label.clone();
        }
        if let Some((k, _)) = ccs.iter().find(|(_, v)| **v == ci)
            && let Some(Some(n)) = cc_numbers.get(*k)
        {
            c.cc = Some(*n);
        }
        made.push(c);
    }
    let mut out = Vec::with_capacity(made.len());
    let mut next = inst.controls.keys().map(|k| k.0 + 1).max().unwrap_or(0);
    for mut c in made {
        c.bindings.truncate(MAX_BINDINGS);
        if validate_control(&c).is_err() {
            notes.skip(
                "ui:control",
                format!("{}: a control the sampler cannot hold was skipped", c.name),
            );
            out.push(None);
            continue;
        }
        c.id = ControlId(next);
        next += 1;
        out.push(Some(c.name.clone()));
        inst.controls.insert(c.id, c);
    }
    if !ccs.is_empty() {
        notes.approx(
            "midi:cc",
            "a controller whose bindings match a UI control's moves that control over its range (the control's mapping, not the controller's own range)",
        );
    }
    out
}

fn no_target(notes: &mut Notes, b: &Element, label: &str) {
    let param = b.attr("parameter").unwrap_or("?");
    notes.skip(
        format!("ui:binding:{param}"),
        format!(
            "{label}: a UI binding with no Beast Sampler target (the control is kept without it)"
        ),
    );
}

/// A knob's bindings: linear and table translations over the knob's range.
fn knob_bindings(
    c: &mut Control,
    e: &Element,
    cx: &Context,
    inst: &HausInstrument,
    notes: &mut Notes,
    label: &str,
    (lo, hi): (f64, f64),
) {
    let norm = |v: f64| {
        if hi > lo {
            ((v - lo) / (hi - lo)).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    };
    for b in e.children_named("binding") {
        let Some(targets) = target(b, cx, inst) else {
            no_target(notes, b, label);
            continue;
        };
        if b.attr("factor").and_then(num).is_some_and(|f| f != 1.0) {
            notes.approx(
                "ui:binding:factor",
                "a binding's input factor is not applied",
            );
        }
        for t in targets {
            let mut cb = ControlBinding::new(t.target.clone(), 0.0, 0.0);
            match translation(b) {
                Translation::Linear(a, z) => {
                    cb.from = t.convert(a);
                    cb.to = t.convert(z);
                }
                Translation::Table(pts) => {
                    let mut p: Vec<[f32; 2]> =
                        pts.iter().map(|(x, y)| [norm(*x), t.convert(*y)]).collect();
                    p.sort_by(|a, b| a[0].total_cmp(&b[0]));
                    p.truncate(MAX_BINDING_POINTS);
                    cb.from = p[0][1];
                    cb.to = p[p.len() - 1][1];
                    cb.points = p;
                }
                Translation::Fixed(v) => {
                    cb.from = t.convert(v);
                    cb.to = cb.from;
                    notes.approx(
                        "ui:binding:fixed_value",
                        "a knob binding with a fixed value holds that value",
                    );
                }
            }
            c.bindings.push(cb);
        }
    }
}

/// A menu's or button's bindings: one table per target, a point per option or state (an
/// option without a binding to the target leaves it at the saved value: the table holds
/// the value the other options give at the nearest option).
fn stepped_bindings(
    c: &mut Control,
    items: &[&Element],
    cx: &Context,
    inst: &HausInstrument,
    notes: &mut Notes,
    label: &str,
) {
    // target -> per item value
    let mut by_target: Vec<(BindingTarget, Vec<Option<f32>>)> = Vec::new();
    for (i, it) in items.iter().enumerate() {
        for b in it.children_named("binding") {
            let Some(targets) = target(b, cx, inst) else {
                no_target(notes, b, label);
                continue;
            };
            let v = match translation(b) {
                Translation::Fixed(v) => v,
                Translation::Linear(a, _) => a,
                Translation::Table(p) => p[0].1,
            };
            for t in targets {
                let y = t.convert(v);
                match by_target.iter_mut().find(|(x, _)| *x == t.target) {
                    Some((_, vals)) => vals[i] = Some(y),
                    None => {
                        let mut vals = vec![None; items.len()];
                        vals[i] = Some(y);
                        by_target.push((t.target, vals));
                    }
                }
            }
        }
    }
    let n = items.len();
    for (target, vals) in by_target {
        if vals.iter().any(Option::is_none) {
            notes.approx(
                "ui:binding:unset",
                "a menu option or button state that leaves a parameter alone holds the nearest option's value",
            );
        }
        // fill gaps from the nearest set value
        let filled: Vec<f32> = (0..n)
            .map(|i| {
                (0..n)
                    .flat_map(|d| [i.checked_sub(d), Some(i + d)])
                    .flatten()
                    .find_map(|j| vals.get(j).copied().flatten())
                    .unwrap_or(0.0)
            })
            .collect();
        let mut cb = ControlBinding::new(target, filled[0], filled[n - 1]);
        if n > 2 {
            cb.points = filled
                .iter()
                .enumerate()
                .map(|(i, y)| [i as f32 / (n - 1) as f32, *y])
                .collect();
            cb.points.truncate(MAX_BINDING_POINTS);
        }
        c.bindings.push(cb);
    }
}
