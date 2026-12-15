//! `sampler.skin_set` (M3b/T4): write, replace or remove a Beast Sampler instrument's skin,
//! its panel layout (`docs/formats/haus-skin.md`). The skin is part of the instrument's own
//! patch value, so this is one undoable, author-attributed patch.
//!
//! Sandboxed: the command never reads or writes files. A skin may use only image files the
//! instrument already lists in `ui` (under `ui/`) or the built-in images (`builtin`: knob,
//! slider, button, background). Writing is strict where loading is lenient: every widget
//! that moves a control must name one of the instrument's controls, kinds must be known and
//! keys spelled right.

use super::util::*;
use crate::*;
use ph_core::*;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

pub fn register(r: &mut Registry) {
    r.register(typed(
        "sampler.skin_set",
        "Write, replace or remove a Beast Sampler instrument's skin (its panel layout: widgets bound to controls by name, image strips, keyboard colours), as one undo step.",
        Scope::Compose,
        MUTATES,
        skin_set,
    ));
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SkinSet {
    /// Instrument id.
    instrument: InstrumentId,
    /// The whole layout, the same keys as ui/skin.toml without format and version: width,
    /// height (skin pixels, 1..=4096), background_color ("#rrggbb"), background (an image),
    /// widget (list): each { kind: knob | slider | menu | button | switch | label | image |
    /// keyboard, x, y, width, height, control (a control's name), image, hover, pressed
    /// (each { file: "ui/...", frames, orientation: vertical | horizontal } or { builtin:
    /// knob | slider | button | background }), text, text_size, text_color, align, keys
    /// [lo, hi], colors [{ lo, hi, color }], keyswitch_color, range_color, active_color }.
    /// Image files must already be in the instrument's ui files; get_state view controls
    /// lists them.
    #[serde(default)]
    skin: Option<Skin>,
    /// Remove the skin: the instrument shows the generic panel again.
    #[serde(default)]
    remove: bool,
}

/// Refuses keys the skin format does not know (loading keeps them; an agent's typo should
/// not be kept silently).
fn no_extra(what: &str, extra: &SkinExtra) -> CmdResult<()> {
    match extra.keys().next() {
        Some(k) => invalid(format!("{what}: unknown key {k:?}")),
        None => Ok(()),
    }
}

/// What `sampler.skin_set` refuses beyond [`validate_skin`].
fn check(inst: &HausInstrument, s: &Skin) -> CmdResult<()> {
    validate_skin(s)?;
    no_extra("skin", &s.extra)?;
    let image_ok = |what: &str, i: &SkinImage| -> CmdResult<()> {
        no_extra(what, &i.extra)?;
        if let Some(f) = &i.file
            && !inst.ui.contains(f)
        {
            let have = if inst.ui.is_empty() {
                "it has none; use a builtin image".to_string()
            } else {
                format!("it has {}", inst.ui.join(", "))
            };
            return invalid(format!(
                "{what}: {f} is not one of {}'s ui files ({have})",
                inst.name
            ));
        }
        Ok(())
    };
    if let Some(b) = &s.background {
        image_ok("background", b)?;
    }
    for (n, w) in s.widgets.iter().enumerate() {
        let what = format!("widget {n} ({})", w.kind.name());
        no_extra(&what, &w.extra)?;
        if let WidgetKind::Other(k) = &w.kind {
            return invalid(format!(
                "{what}: unknown kind {k:?}: knob, slider, menu, button, switch, label, image or keyboard"
            ));
        }
        for i in w.images() {
            image_ok(&what, i)?;
        }
        match &w.control {
            Some(c) if inst.control_named(c).is_none() => {
                let names: Vec<&str> = inst.controls.values().map(|c| c.name.as_str()).collect();
                return invalid(format!(
                    "{what}: {} has no control named {c:?} (controls: {})",
                    inst.name,
                    if names.is_empty() {
                        "none; add them with sampler.control_add".to_string()
                    } else {
                        names.join(", ")
                    }
                ));
            }
            None if w.kind.drives_control() => {
                return invalid(format!("{what} needs a control (by name)"));
            }
            _ => {}
        }
        if w.kind == WidgetKind::Image && w.image.is_none() {
            return invalid(format!("{what} needs an image"));
        }
    }
    Ok(())
}

fn skin_set(ctx: &mut CommandCtx<'_>, p: SkinSet) -> CmdResult<CommandOutput> {
    let inst = ctx.project.instrument(p.instrument)?;
    let name = inst.name.clone();
    let skin = match (p.skin, p.remove) {
        (Some(_), true) => return invalid("give a skin or remove: true, not both"),
        (None, false) => return invalid("give a skin, or remove: true"),
        (Some(mut s), false) => {
            // a skin written here is the person's own, even one read from a generated skin
            // (M3b/T6): a later KSP re-apply leaves it alone
            s.extra.remove(ph_sampler_formats::ksp_ui::GENERATED);
            check(inst, &s)?;
            Some(s)
        }
        (None, true) => {
            if inst.skin.is_none() {
                return invalid(format!("{name} has no skin"));
            }
            None
        }
    };
    let widgets = skin.as_ref().map_or(0, |s| s.widgets.len());
    let removed = skin.is_none();
    let mut ed = Edit::new(ctx.project);
    ed.update_instrument(p.instrument, |i| i.skin = skin)?;
    let warnings = skin_warnings(ed.project().instrument(p.instrument)?);
    Ok(CommandOutput::from_edit(
        ed,
        json!({ "instrument": p.instrument, "widgets": widgets, "warnings": warnings }),
        if removed {
            format!("removed {name}'s skin: the generic panel shows again")
        } else {
            format!(
                "set {name}'s skin ({})",
                plural(widgets, "widget", "widgets")
            )
        },
    ))
}
