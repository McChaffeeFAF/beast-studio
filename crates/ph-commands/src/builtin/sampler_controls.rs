//! `sampler.control_*` and `sampler.script_*` (M3b/T0): instrument controls and the
//! instrument script. Controls and the script are project objects
//! (`instrument/<i>/control/<c>`, `instrument/<i>/script`), so every edit here is an
//! ordinary undoable, author-attributed patch set. Luau scripts run since M3b/T3; KSP since
//! M3b/T5. `sampler.script_set` stores them and `sampler.script_log` reads what
//! the engine's script host logged. See `docs/formats/script-host.md`.

use super::util::*;
use crate::*;
use ph_core::*;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub fn register(r: &mut Registry) {
    r.register(typed(
        "sampler.control_add",
        "Add a control (knob, slider, menu, button, switch or label) to a Beast Sampler instrument.",
        Scope::Compose,
        MUTATES,
        control_add,
    ));
    r.register(typed(
        "sampler.control_set",
        "Move a sampler instrument control to a value, or change how it is defined.",
        Scope::Compose,
        MUTATES,
        control_set,
    ));
    r.register(typed(
        "sampler.control_bind",
        "Bind a sampler instrument control to group, zone or instrument parameters or script variables.",
        Scope::Compose,
        MUTATES,
        control_bind,
    ));
    r.register(typed(
        "sampler.control_remove",
        "Remove a control from a Beast Sampler instrument.",
        Scope::Compose,
        MUTATES,
        control_remove,
    ));
    r.register(typed(
        "sampler.script_set",
        "Set or remove a Beast Sampler instrument's script (Luau or KSP text), as one undo step.",
        Scope::Compose,
        MUTATES,
        script_set,
    ));
    r.register(typed(
        "sampler.script_persist",
        "Write a sampler instrument script's persistent values (KSP make_persistent) back into the instrument, as one undo step; nothing changes when they are already saved.",
        Scope::Compose,
        MUTATES,
        script_persist,
    ));
    r.register(typed(
        "sampler.script_log",
        "Read a sampler instrument's script: language, file, and the errors and log lines its instances wrote.",
        Scope::Read,
        READ,
        script_log,
    ));
}

/// Control fields `control_set` accepts in `set`.
const CONTROL_FIELDS: &[&str] = &[
    "name", "label", "kind", "min", "max", "default", "display", "cc",
];

fn control_name(p: &Project, i: InstrumentId, c: ControlId) -> CmdResult<String> {
    Ok(p.instrument(i)?.control(c)?.name.clone())
}

// ------------------------------------------------------------------------- control_add

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ControlAdd {
    /// Instrument id.
    instrument: InstrumentId,
    /// The name scripts and skins use: letters, digits and _, not starting with a digit,
    /// unique in the instrument.
    name: String,
    /// knob | slider | menu | button | switch | label.
    kind: ControlKind,
    /// Text on the panel (default: the name).
    #[serde(default)]
    label: Option<String>,
    /// Range low end. Default 0.
    #[serde(default)]
    min: Option<f32>,
    /// Range high end. Default 1 (menus: number of labels - 1; labels: 0).
    #[serde(default)]
    max: Option<f32>,
    /// Starting value and reset value (default min); the control starts here.
    #[serde(default)]
    default: Option<f32>,
    /// Shown unit: none | db | percent | seconds | milliseconds | hz | semitones | cents | pan.
    #[serde(default)]
    unit: Option<ControlUnit>,
    /// Positions of a stepped knob or slider (at least 2).
    #[serde(default)]
    steps: Option<u32>,
    /// Menu item names, in value order (menus need at least one).
    #[serde(default)]
    labels: Vec<String>,
    /// MIDI controller (0..127) that moves it, live or from a controller lane.
    #[serde(default)]
    cc: Option<u8>,
    /// What it moves (same shape as sampler.control_bind's add).
    #[serde(default)]
    bindings: Vec<ControlBinding>,
}

fn control_add(ctx: &mut CommandCtx<'_>, p: ControlAdd) -> CmdResult<CommandOutput> {
    let inst_name = ctx.project.instrument(p.instrument)?.name.clone();
    let (lo, hi) = match p.kind {
        ControlKind::Menu => (0.0, p.labels.len().saturating_sub(1) as f32),
        ControlKind::Label => (0.0, 0.0),
        _ => (0.0, 1.0),
    };
    let mut c = Control::new(&p.name, p.kind, p.min.unwrap_or(lo), p.max.unwrap_or(hi));
    c.label = p.label.unwrap_or_default();
    c.default = p.default.unwrap_or(c.min);
    c.value = c.default;
    c.display = ControlDisplay {
        unit: p.unit.unwrap_or_default(),
        steps: p.steps,
        labels: p.labels,
    };
    c.cc = p.cc;
    c.bindings = p.bindings;
    let mut ed = Edit::new(ctx.project);
    let id = ed.add_control(p.instrument, c)?;
    Ok(CommandOutput::from_edit(
        ed,
        json!({ "instrument": p.instrument, "control": id,
                "param": control_param_id(id) }),
        format!("added control {} to {inst_name}", p.name),
    ))
}

// ------------------------------------------------------------------------- control_set

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ControlSet {
    /// Instrument id.
    instrument: InstrumentId,
    /// Control id.
    control: ControlId,
    /// Move the control here (clamped to its range, snapped to its steps). This is the
    /// model value; automation of channel param ctl.<id> overrides it while it plays.
    #[serde(default)]
    value: Option<f32>,
    /// Move the control back to its default (what the panel's double-click does).
    #[serde(default)]
    reset: bool,
    /// Definition fields to change: name, label, kind, min, max, default, display ({unit,
    /// steps, labels}), cc (null clears). The value is clamped into a changed range.
    #[serde(default)]
    set: Map<String, Value>,
}

fn control_set(ctx: &mut CommandCtx<'_>, p: ControlSet) -> CmdResult<CommandOutput> {
    let c = ctx.project.instrument(p.instrument)?.control(p.control)?;
    if p.value.is_none() && !p.reset && p.set.is_empty() {
        return invalid("give a value, reset: true or fields to set");
    }
    if p.reset && p.value.is_some() {
        return invalid("give a value or reset: true, not both");
    }
    let mut new = super::sampler::merged("control", c, &p.set, CONTROL_FIELDS)?;
    let to = if p.reset { Some(new.default) } else { p.value };
    new.value = new.snap(to.unwrap_or(new.value));
    new.default = new.snap(new.default);
    let value = new.value;
    let mut ed = Edit::new(ctx.project);
    ed.update_control(p.instrument, p.control, |c| *c = new)?;
    let name = control_name(ed.project(), p.instrument, p.control)?;
    Ok(CommandOutput::from_edit(
        ed,
        json!({ "control": p.control, "value": value }),
        if p.set.is_empty() && p.reset {
            format!("reset {name} to {value}")
        } else if p.set.is_empty() {
            format!("moved {name} to {value}")
        } else {
            format!("changed control {name}")
        },
    ))
}

// ------------------------------------------------------------------------- control_bind

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ControlBind {
    /// Instrument id.
    instrument: InstrumentId,
    /// Control id.
    control: ControlId,
    /// Drop the control's current bindings first.
    #[serde(default)]
    clear: bool,
    /// Bindings to add. Each: target ({"kind": "instrument", "param"} | {"kind": "group",
    /// "group", "param"} | {"kind": "zone", "zone", "param"} | {"kind": "lfo", "group",
    /// "lfo" (0-3), "param": "rate" (Hz) | "depth" (factor on its routes)} | {"kind":
    /// "effect", "group", "slot" (index in the group's effects), "param" (the effect's
    /// parameter id)} | {"kind": "script", "variable"}), from (target value at the
    /// control's min), to (at its max), optional curve (linear | exponential: even ratio
    /// steps, from and to above 0) and optional points ([[x, value], ...], x rising over
    /// 0..1 of the control's range: a table instead of from..to). param: gain (linear
    /// factor, 1 = unchanged; gains multiply) | volume (dB) | pan (-1..1) | tune
    /// (semitones) | fine (cents) | cutoff (Hz) | resonance (dB) | delay | attack | hold |
    /// decay | release (seconds) | sustain (0..1) | filter_delay .. filter_release,
    /// filter_sustain (the filter envelope) | filter_env_depth (cents). Zones take gain,
    /// volume, pan, tune and fine; instrument targets other than those apply to every
    /// group. Envelope stages apply to the next notes; the rest follow sounding notes.
    /// Script-variable bindings have no effect yet (a Luau script hears controls through
    /// on_control; a KSP widget variable is bound to the control of its name).
    #[serde(default)]
    add: Vec<ControlBinding>,
}

fn control_bind(ctx: &mut CommandCtx<'_>, p: ControlBind) -> CmdResult<CommandOutput> {
    ctx.project.instrument(p.instrument)?.control(p.control)?;
    if !p.clear && p.add.is_empty() {
        return invalid("give bindings to add, or clear: true");
    }
    let n = p.add.len();
    let mut ed = Edit::new(ctx.project);
    ed.update_control(p.instrument, p.control, |c| {
        if p.clear {
            c.bindings.clear();
        }
        c.bindings.extend(p.add);
    })?;
    let c = ed.project().instrument(p.instrument)?.control(p.control)?;
    let (name, total) = (c.name.clone(), c.bindings.len());
    Ok(CommandOutput::from_edit(
        ed,
        json!({ "control": p.control, "bindings": total }),
        format!(
            "{} {name}{}",
            if n == 0 {
                "unbound".to_string()
            } else {
                format!("bound {} to", plural(n, "target", "targets"))
            },
            if p.clear && n > 0 {
                " (replacing its old ones)"
            } else {
                ""
            }
        ),
    ))
}

// ------------------------------------------------------------------------- control_remove

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ControlRemove {
    /// Instrument id.
    instrument: InstrumentId,
    /// Control id.
    control: ControlId,
}

fn control_remove(ctx: &mut CommandCtx<'_>, p: ControlRemove) -> CmdResult<CommandOutput> {
    let name = control_name(ctx.project, p.instrument, p.control)?;
    let mut ed = Edit::new(ctx.project);
    ed.remove_control(p.instrument, p.control)?;
    Ok(CommandOutput::from_edit(
        ed,
        json!({ "control": p.control }),
        format!("removed control {name}"),
    ))
}

// ------------------------------------------------------------------------- script_set

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ScriptSet {
    /// Instrument id.
    instrument: InstrumentId,
    /// The script text (UTF-8, at most 1 MiB). Omit with remove: true.
    #[serde(default)]
    source: Option<String>,
    /// luau | ksp. Default: the current script's language, else luau.
    #[serde(default)]
    language: Option<ScriptLanguage>,
    /// File it is saved as in the instrument folder, under scripts/. Default: the current
    /// file, else scripts/main.luau or scripts/main.ksp.
    #[serde(default)]
    file: Option<String>,
    /// Remove the script.
    #[serde(default)]
    remove: bool,
}

fn runs_from(l: ScriptLanguage) -> &'static str {
    match l {
        ScriptLanguage::Luau => "Luau scripts run from M3b/T3",
        ScriptLanguage::Ksp => {
            "KSP scripts run since M3b/T5 (unsupported names are logged and skipped)"
        }
    }
}

fn script_set(ctx: &mut CommandCtx<'_>, p: ScriptSet) -> CmdResult<CommandOutput> {
    let inst = ctx.project.instrument(p.instrument)?;
    let name = inst.name.clone();
    let mut ed = Edit::new(ctx.project);
    if p.remove {
        if p.source.is_some() || p.language.is_some() || p.file.is_some() {
            return invalid("remove: true takes no source, language or file");
        }
        if inst.script.is_none() {
            return invalid(format!("{name} has no script"));
        }
        ed.set_script(p.instrument, None)?;
        return Ok(CommandOutput::from_edit(
            ed,
            json!({ "instrument": p.instrument, "script": Value::Null }),
            format!("removed the script of {name}"),
        ));
    }
    let Some(source) = p.source else {
        return invalid("give the script text as source (or remove: true)");
    };
    let old = inst.script.as_ref();
    let language = p
        .language
        .or(old.map(|s| s.language))
        .unwrap_or(ScriptLanguage::Luau);
    let file = match (p.file, old) {
        (Some(f), _) => f,
        (None, Some(o)) if o.language == language => o.file.clone(),
        _ => language.default_file().to_string(),
    };
    // the values the running script reported are the ones to keep (M3b/T6): the saved copy
    // can be older than what the person moved since
    let persistent = match ctx
        .host
        .script_status(ctx.project, p.instrument, ctx.pending)
    {
        Ok(st) => st.instances.into_iter().find_map(|i| i.persistent),
        Err(_) => None,
    }
    .or_else(|| old.map(|s| s.persistent.clone()))
    .unwrap_or_default();
    let before = ph_sampler_formats::ksp_ui::declared_names(inst);
    let script = InstrumentScript {
        language,
        file: file.clone(),
        source,
        persistent,
    };
    let bytes = script.source.len();
    ed.set_script(p.instrument, Some(script))?;
    let mut out = json!({ "instrument": p.instrument, "language": language, "file": file,
                          "bytes": bytes, "note": runs_from(language) });
    if language == ScriptLanguage::Ksp {
        out["controls"] = ksp_controls(&mut ed, p.instrument, &before)?;
    }
    Ok(CommandOutput::from_edit(
        ed,
        out,
        format!("set the {} script of {name} ({file})", language.name()),
    ))
}

/// Makes the instrument's controls (and generated skin) match its KSP script's widgets, in
/// `ed` (M3b/T6, `ph_sampler_formats::ksp_ui`): what was made, updated, left out, and the
/// names `before` (the old script's widgets) that the new script no longer declares (their
/// controls stay).
pub(crate) fn ksp_controls(
    ed: &mut Edit,
    instrument: InstrumentId,
    before: &[String],
) -> CmdResult<Value> {
    let old = ed.project().instrument(instrument)?.clone();
    let mut inst = old.clone();
    let r = match ph_sampler_formats::ksp_ui::apply(&mut inst) {
        Ok(r) => r,
        Err(e) => {
            return Ok(json!({ "error": e,
                "note": "the script's widgets were not made into controls; the controls are as they were" }));
        }
    };
    for c in inst.controls.values() {
        match old.controls.get(&c.id) {
            Some(o) if o == c => {}
            Some(_) => {
                let c = c.clone();
                ed.update_control(instrument, c.id, |x| *x = c)?;
            }
            None => {
                ed.add_control(instrument, c.clone())?;
            }
        }
    }
    if inst.skin != old.skin {
        let skin = inst.skin.clone();
        ed.update_instrument(instrument, |i| i.skin = skin)?;
    }
    let now = ph_sampler_formats::ksp_ui::declared_names(&inst);
    let gone: Vec<&String> = before
        .iter()
        .filter(|n| !now.iter().any(|m| m.eq_ignore_ascii_case(n)))
        .filter(|n| inst.control_named(n).is_some())
        .collect();
    Ok(
        json!({ "created": r.created, "updated": r.updated, "skipped": r.notes,
               "no_longer_declared": gone, "skin": r.skin.name() }),
    )
}

// --------------------------------------------------------------------- script_persist

/// Writes back what the script reported (the first playing instance that reported any): a
/// patch of `instrument/<i>/script` only when the values differ from the saved ones, so
/// calling it on every save adds no undo steps when nothing moved. Never from the audio
/// thread: the engine only reports, this command writes.
fn script_persist(ctx: &mut CommandCtx<'_>, p: InstrumentOnly) -> CmdResult<CommandOutput> {
    let inst = ctx.project.instrument(p.instrument)?;
    let name = inst.name.clone();
    let Some(script) = inst.script.clone() else {
        return invalid(format!("{name} has no script"));
    };
    let status = ctx
        .host
        .script_status(ctx.project, p.instrument, ctx.pending)?;
    let Some(values) = status.instances.into_iter().find_map(|i| i.persistent) else {
        return Ok(CommandOutput::value(json!({
            "instrument": p.instrument, "written": false,
            "note": "no running instance has reported persistent values"
        })));
    };
    if values == script.persistent {
        return Ok(CommandOutput::value(json!({
            "instrument": p.instrument, "written": false, "persistent": values,
            "note": "already saved"
        })));
    }
    let mut ed = Edit::new(ctx.project);
    let n = values.len();
    ed.set_script(
        p.instrument,
        Some(InstrumentScript {
            persistent: values.clone(),
            ..script
        }),
    )?;
    Ok(CommandOutput::from_edit(
        ed,
        json!({ "instrument": p.instrument, "written": true, "persistent": values }),
        format!("saved {n} persistent script values of {name}"),
    ))
}

// ------------------------------------------------------------------------- script_log

fn script_log(ctx: &mut CommandCtx<'_>, p: InstrumentOnly) -> CmdResult<CommandOutput> {
    let inst = ctx.project.instrument(p.instrument)?;
    let status = ctx
        .host
        .script_status(ctx.project, p.instrument, ctx.pending)?;
    let script = inst.script.as_ref().map(|s| {
        json!({ "language": s.language, "file": s.file, "bytes": s.source.len(),
                "note": runs_from(s.language) })
    });
    // every instance's errors with their script lines, oldest first (M3b/T6): what the
    // editor marks in its gutter
    let errors: Vec<Value> = status
        .instances
        .iter()
        .flat_map(|i| {
            i.lines.iter().filter(|l| l.level == "error").map(move |l| {
                json!({ "channel": i.channel, "time": l.time, "line": l.line,
                        "message": l.message })
            })
        })
        .collect();
    Ok(CommandOutput::value(json!({
        "instrument": p.instrument,
        "script": script,
        "instances": status.instances,
        "errors": errors,
    })))
}

use super::sampler::InstrumentOnly;
