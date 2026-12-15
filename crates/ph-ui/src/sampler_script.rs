//! The Beast Sampler window's Script tab (M3b/T3, the editor M3b/T6 per owner decision 4) and
//! the live-latency readout (owner decision 5).
//!
//! - **Editor:** the instrument's script, highlighted ([`crate::script_highlight`]: Luau or
//!   KSP), with line numbers. A line with an error from the script log is marked in the gutter
//!   and underlined; its message shows on hover.
//! - **Apply** (the button or Ctrl+Enter in the editor) sends `sampler.script_set` as the
//!   person: one undo step in History, exactly like an agent's. The engine restarts the script
//!   as the host contract says (a new instance at time 0) and the transport keeps playing.
//! - **Unapplied edits** are a draft kept per instrument in [`AppCore::script_drafts`] while
//!   the window is open. They never touch the project until applied; the tab says so, and
//!   Revert drops them. A buffer without a draft follows the project (an agent's edit, an
//!   undo), and a draft the project has caught up with (after Apply) is dropped.
//! - **Text undo** inside the editor (Ctrl+Z while it has focus) is the text box's own, not
//!   project history: the global shortcuts are off while text has focus.
//! - **Beside the editor:** the language and file, whether it runs, the live log (newest last)
//!   and the engine's script-underrun count.
//! - **Readout:** a scripted instrument hears live input one block late; the window's header
//!   says so next to the instrument, for example "+5.3 ms live, scripted".
//!
//! The readouts come from [`crate::live::Live`] (the poller thread), so drawing never waits
//! on the engine. Error lines refer to the applied script; while the buffer has unapplied
//! edits they are still shown, and the hover says so.

use crate::core::AppCore;
use crate::hint::HintExt;
use crate::script_highlight;
use crate::theme::Theme;
use crate::widgets;
use egui::{FontId, Id, Key, Modifiers, RichText, Sense, Ui, Vec2};
use ph_core::{ChannelId, HausInstrument, InstrumentId, ScriptLanguage};
use std::collections::{BTreeMap, BTreeSet};

/// An unapplied edit of an instrument's script (never project data).
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptDraft {
    pub text: String,
    pub language: ScriptLanguage,
}

/// The editor's apply shortcut, shown on the button.
pub const APPLY_SHORTCUT: &str = "Ctrl+Enter";

/// A new Luau script's text.
pub const NEW_LUAU: &str = "-- Beast Sampler script (Luau). See docs/formats/luau-api.md.\n\
function on_note(e)\nend\n";

/// A new KSP script's text.
pub const NEW_KSP: &str = "{ Beast Sampler script (KSP). }\non init\nend on\n\non note\nend on\n";

/// The readout text for `latency_frames` at `sample_rate`: "+5.3 ms live, scripted".
pub fn latency_text(latency_frames: u32, sample_rate: u32) -> String {
    let ms = latency_frames as f64 * 1000.0 / sample_rate.max(1) as f64;
    format!("+{ms:.1} ms live, scripted")
}

fn language_name(l: ScriptLanguage) -> &'static str {
    match l {
        ScriptLanguage::Luau => "luau",
        ScriptLanguage::Ksp => "ksp",
    }
}

fn language_title(l: ScriptLanguage) -> &'static str {
    match l {
        ScriptLanguage::Luau => "Luau",
        ScriptLanguage::Ksp => "KSP",
    }
}

/// True when the instrument has a script this build runs.
pub fn script_runs(inst: &HausInstrument) -> bool {
    inst.script
        .as_ref()
        .is_some_and(|s| ph_engine::script_language_runs(language_name(s.language)))
}

/// The header readout: shown when the instrument's script runs.
pub fn readout(ui: &mut Ui, live: &crate::live::Live, inst: &HausInstrument, theme: &Theme) {
    if !script_runs(inst) {
        return;
    }
    let text = latency_text(live.script_latency_frames, live.stats.sample_rate);
    let r = ui.label(RichText::new(&text).color(theme.colors.warn));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
}

/// Errors by script line: the newest message for each line that has one.
pub fn errors_by_line(lines: &[ph_engine::ScriptLine]) -> BTreeMap<u32, String> {
    lines
        .iter()
        .filter(|l| l.level == "error")
        .filter_map(|l| l.line.map(|n| (n, l.message.clone())))
        .collect()
}

/// How many log lines the panel shows (the engine keeps up to 500).
const LOG_SHOWN: usize = 200;

/// The editor's text-box id for an instrument (its local undo lives under it).
pub fn editor_id(inst: InstrumentId) -> Id {
    Id::new(("script_editor", inst))
}

/// The text the editor shows and whether it differs from the applied script: the draft if
/// there is one, else the project's script.
pub fn buffer(core: &AppCore, inst: &HausInstrument) -> Option<(ScriptDraft, bool)> {
    let applied = inst.script.as_ref().map(|s| ScriptDraft {
        text: s.source.clone(),
        language: s.language,
    });
    match core.script_drafts.get(&inst.id) {
        Some(d) => Some((d.clone(), applied.as_ref() != Some(d))),
        None => applied.map(|a| (a, false)),
    }
}

/// Drops `inst`'s draft when the project's script equals it (Apply landed, or the same text
/// came from elsewhere).
fn settle_draft(core: &mut AppCore, inst: &HausInstrument) {
    let caught_up = match (core.script_drafts.get(&inst.id), &inst.script) {
        (Some(d), Some(s)) => d.text == s.source && d.language == s.language,
        _ => false,
    };
    if caught_up {
        core.script_drafts.remove(&inst.id);
    }
}

/// The Script tab.
pub fn panel(
    ui: &mut Ui,
    core: &mut AppCore,
    inst: &HausInstrument,
    channel: ChannelId,
    theme: &Theme,
) {
    let c = &theme.colors;
    settle_draft(core, inst);
    let live = core.link.snapshot();
    let Some((draft, dirty)) = buffer(core, inst) else {
        ui.label(RichText::new("This instrument has no script.").color(c.dim));
        ui.horizontal(|ui| {
            for (label, language, text) in [
                ("New Luau script", ScriptLanguage::Luau, NEW_LUAU),
                ("New KSP script", ScriptLanguage::Ksp, NEW_KSP),
            ] {
                if widgets::btn(ui, label).clicked() {
                    core.script_drafts.insert(
                        inst.id,
                        ScriptDraft {
                            text: text.into(),
                            language,
                        },
                    );
                }
            }
        });
        ui.label(RichText::new("Agents add one with sampler.script_set.").color(c.faint));
        return;
    };
    let instance = live.scripts.iter().find(|s| s.channel == channel);
    let runs = script_runs(inst);
    let mut apply = false;
    let mut revert = false;
    ui.horizontal_wrapped(|ui| {
        widgets::badge(ui, language_title(draft.language), c.accent_dim, theme);
        let file = match &inst.script {
            Some(s) => format!("{} · {} bytes", s.file, s.source.len()),
            None => "not applied yet".to_string(),
        };
        ui.label(RichText::new(file).color(c.dim));
        if inst.script.is_some() {
            let (state, colour) = match (runs, instance.map(|i| i.running)) {
                (false, _) => ("does not run in this build (KSP: M3b/T5)", c.faint),
                (true, Some(true)) => ("running", c.ok),
                (true, Some(false)) => ("stopped: the instrument plays unscripted", c.error),
                (true, None) => ("starting", c.dim),
            };
            let label = format!("Script {state}");
            let r = ui.label(RichText::new(&label).color(colour));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));
        }
        if dirty {
            widgets::badge(ui, "Unapplied edits", c.warn, theme);
        }
        let r = widgets::btn_enabled(ui, dirty, "Apply").hint(
            "Apply",
            "",
            &format!("click or {APPLY_SHORTCUT}: one undo step"),
        );
        apply |= r.clicked();
        let r = widgets::btn_enabled(ui, dirty, "Revert").hint(
            "Revert",
            "",
            "drop the unapplied edits",
        );
        revert |= r.clicked();
    });
    if runs {
        ui.horizontal_wrapped(|ui| {
            readout(ui, &live, inst, theme);
            let u = format!("Script underruns: {}", live.stats.script_underruns);
            let colour = if live.stats.script_underruns > 0 {
                c.warn
            } else {
                c.dim
            };
            let r = ui.label(RichText::new(&u).color(colour));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &u));
        });
    }
    let lines = instance.map_or(&[][..], |i| &i.lines[..]);
    let errors = if inst.script.is_some() {
        errors_by_line(lines)
    } else {
        BTreeMap::new()
    };
    ui.add_space(4.0);
    let mut text = draft.text.clone();
    let full = ui.available_width();
    let log_w = (full * 0.36).clamp(220.0, 480.0);
    let edit_w = (full - log_w - 12.0).max(240.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui(Vec2::new(edit_w, 0.0), |ui| {
            ui.set_width(edit_w);
            let out = editor(
                ui,
                inst.id,
                &mut text,
                draft.language,
                &errors,
                dirty,
                theme,
            );
            apply |= out;
        });
        ui.add_space(12.0);
        ui.allocate_ui(Vec2::new(log_w, 0.0), |ui| {
            ui.set_width(log_w);
            log(ui, &live, instance, lines, theme);
        });
    });
    if text != draft.text {
        core.script_drafts.insert(
            inst.id,
            ScriptDraft {
                text: text.clone(),
                language: draft.language,
            },
        );
    }
    let dirty_now = buffer(core, inst).is_some_and(|(_, d)| d);
    if apply && dirty_now {
        core.send(crate::mapping_sampler::script_set(
            inst.id,
            &text,
            draft.language,
        ));
    }
    if revert {
        core.script_drafts.remove(&inst.id);
    }
}

/// The code editor: a line-number gutter (error lines marked, the message on hover) beside a
/// highlighted text box. Returns true when the apply shortcut was pressed in it.
fn editor(
    ui: &mut Ui,
    inst: InstrumentId,
    text: &mut String,
    language: ScriptLanguage,
    errors: &BTreeMap<u32, String>,
    dirty: bool,
    theme: &Theme,
) -> bool {
    let c = &theme.colors;
    let id = editor_id(inst);
    // the shortcut, taken before the text box sees the key (it would insert a newline)
    let apply = ui.memory(|m| m.has_focus(id))
        && ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
    let font = FontId::new(12.5, crate::fonts::mono());
    let n_lines = text.split('\n').count().max(1);
    let digits = n_lines.to_string().len().max(3) as f32;
    let char_w = ui.fonts_mut(|f| f.glyph_width(&font, '0'));
    let gutter_w = digits * char_w + 20.0;
    let error_lines: BTreeSet<u32> = errors.keys().copied().collect();
    let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
        let job =
            script_highlight::layout(language, buf.as_str(), theme, font.clone(), &error_lines);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    let mut row_tops: Vec<(f32, f32)> = Vec::new();
    let mut gutter = egui::Rect::NOTHING;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::new(gutter_w, 0.0), Sense::hover());
        gutter = rect;
        let out = egui::TextEdit::multiline(text)
            .id(id)
            .code_editor()
            .font(font.clone())
            .desired_width(ui.available_width())
            .desired_rows(n_lines.clamp(12, 40))
            .lock_focus(true)
            .margin(Vec2::new(6.0, 4.0))
            .layouter(&mut layouter)
            .show(ui);
        let r = &out.response.response;
        r.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Script editor")
        });
        if dirty {
            ui.painter().rect_stroke(
                r.rect,
                theme.metrics.radius_sm,
                egui::Stroke::new(1.0, c.warn),
                egui::StrokeKind::Inside,
            );
        }
        // one row per line (no wrapping): where each line sits, for the gutter
        for row in &out.galley.rows {
            let rr = row.rect().translate(out.galley_pos.to_vec2());
            if row_tops.last().is_none_or(|(_, b)| rr.min.y >= *b - 0.5) {
                row_tops.push((rr.min.y, rr.max.y));
            }
        }
        gutter = egui::Rect::from_min_max(
            egui::pos2(gutter.min.x, r.rect.min.y),
            egui::pos2(gutter.min.x + gutter_w, r.rect.max.y),
        );
    });
    // the gutter: line numbers, error marks with their message on hover
    let painter = ui.painter_at(gutter);
    painter.rect_filled(gutter, 0.0, c.bg1);
    for (i, (y0, y1)) in row_tops.iter().enumerate() {
        let n = i as u32 + 1;
        let err = errors.get(&n);
        let row =
            egui::Rect::from_min_max(egui::pos2(gutter.min.x, *y0), egui::pos2(gutter.max.x, *y1));
        let colour = if err.is_some() { c.error } else { c.dim };
        painter.text(
            egui::pos2(row.max.x - 8.0, row.center().y),
            egui::Align2::RIGHT_CENTER,
            n.to_string(),
            font.clone(),
            colour,
        );
        let name = match err {
            Some(e) => format!("line {n}: error: {e}"),
            None => format!("line {n}"),
        };
        let r = ui.interact(row, Id::new(("script_line", inst, n)), Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &name));
        if let Some(e) = err {
            painter.circle_filled(egui::pos2(row.min.x + 5.0, row.center().y), 3.0, c.error);
            let tip = if dirty {
                format!("line {n} (in the applied script): {e}")
            } else {
                format!("line {n}: {e}")
            };
            r.on_hover_text(RichText::new(tip).color(c.error));
        }
    }
    apply
}

/// The live log beside the editor (newest last).
fn log(
    ui: &mut Ui,
    live: &crate::live::Live,
    instance: Option<&ph_engine::ScriptInstance>,
    lines: &[ph_engine::ScriptLine],
    theme: &Theme,
) {
    let c = &theme.colors;
    let total = instance.map_or(0, |i| i.total);
    ui.label(RichText::new(format!("Log ({total} lines written)")).color(c.dim));
    if lines.is_empty() {
        ui.label(RichText::new("Nothing logged yet.").color(c.faint));
    }
    let mono = FontId::new(12.0, crate::fonts::mono());
    let sr = live.stats.sample_rate.max(1) as f64;
    egui::ScrollArea::vertical()
        .id_salt("script_log")
        .max_height(420.0)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for l in lines.iter().rev().take(LOG_SHOWN).rev() {
                let at = match l.line {
                    Some(n) => format!(" line {n}"),
                    None => String::new(),
                };
                let text = format!(
                    "{:>8.3} s  {}{at}: {}",
                    l.time as f64 / sr,
                    l.level,
                    l.message
                );
                let colour = match l.level {
                    "error" => c.error,
                    "warning" => c.warn,
                    _ => c.text,
                };
                let r = ui.add(
                    egui::Label::new(RichText::new(&text).font(mono.clone()).color(colour)).wrap(),
                );
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_readout_is_one_block_in_milliseconds() {
        assert_eq!(latency_text(256, 48_000), "+5.3 ms live, scripted");
        assert_eq!(latency_text(512, 44_100), "+11.6 ms live, scripted");
    }

    #[test]
    fn errors_are_found_by_line_newest_first() {
        let l = |level, line, m: &str| ph_engine::ScriptLine {
            time: 0,
            level,
            line,
            message: m.into(),
        };
        let e = errors_by_line(&[
            l("error", Some(3), "old"),
            l("info", Some(4), "fine"),
            l("error", None, "somewhere"),
            l("error", Some(3), "new"),
        ]);
        assert_eq!(e.len(), 1);
        assert_eq!(e[&3], "new");
    }
}
