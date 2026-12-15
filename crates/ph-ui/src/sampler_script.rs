//! The Beast Sampler window's script panel and the live-latency readout (M3b/T3, owner
//! decision 5). Read-only: the full editor with syntax highlighting is M3b/T6; scripts are
//! set with `sampler.script_set` (agents) until then.
//!
//! - **Script tab:** the language and file, whether it runs, the script's text with line
//!   numbers (a line with an error is marked, its message beside it), the live log (newest
//!   last) and the engine's script-underrun count.
//! - **Readout:** a scripted instrument hears live input one block late; the window's header
//!   says so next to the instrument, for example "+5.3 ms live, scripted".
//!
//! The readouts come from [`crate::live::Live`] (the poller thread), so drawing never waits
//! on the engine.

use crate::theme::Theme;
use crate::widgets;
use egui::{FontId, RichText, Ui};
use ph_core::{ChannelId, HausInstrument, ScriptLanguage};
use std::collections::BTreeMap;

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

/// The Script tab.
pub fn panel(
    ui: &mut Ui,
    live: &crate::live::Live,
    inst: &HausInstrument,
    channel: ChannelId,
    theme: &Theme,
) {
    let c = &theme.colors;
    let Some(script) = &inst.script else {
        ui.label(RichText::new("This instrument has no script.").color(c.dim));
        ui.label(
            RichText::new("Agents add one with sampler.script_set; the editor comes with M3b/T6.")
                .color(c.faint),
        );
        return;
    };
    let instance = live.scripts.iter().find(|s| s.channel == channel);
    let runs = script_runs(inst);
    ui.horizontal_wrapped(|ui| {
        let lang = match script.language {
            ScriptLanguage::Luau => "Luau",
            ScriptLanguage::Ksp => "KSP",
        };
        widgets::badge(ui, lang, c.accent_dim, theme);
        let file = format!("{} · {} bytes", script.file, script.source.len());
        ui.label(RichText::new(file).color(c.dim));
        let (state, colour) = match (runs, instance.map(|i| i.running)) {
            (false, _) => ("does not run in this build (KSP: M3b/T5)", c.faint),
            (true, Some(true)) => ("running", c.ok),
            (true, Some(false)) => ("stopped: the instrument plays unscripted", c.error),
            (true, None) => ("starting", c.dim),
        };
        let label = format!("Script {state}");
        let r = ui.label(RichText::new(&label).color(colour));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &label));
    });
    if runs {
        ui.horizontal_wrapped(|ui| {
            readout(ui, live, inst, theme);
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
    let errors = errors_by_line(lines);
    ui.add_space(4.0);
    ui.label(RichText::new("Source").color(c.dim));
    let mono = FontId::new(12.0, crate::fonts::mono());
    egui::Grid::new(("script_source", inst.id))
        .num_columns(3)
        .spacing([8.0, 0.0])
        .show(ui, |ui| {
            for (i, text) in script.source.lines().enumerate() {
                let n = i as u32 + 1;
                let err = errors.get(&n);
                let colour = if err.is_some() { c.error } else { c.faint };
                ui.label(
                    RichText::new(format!("{n:>4}"))
                        .font(mono.clone())
                        .color(colour),
                );
                let r = ui.label(RichText::new(text).font(mono.clone()).color(c.text));
                let name = match err {
                    Some(e) => format!("line {n}: error: {e}"),
                    None => format!("line {n}"),
                };
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &name));
                match err {
                    Some(e) => ui.label(RichText::new(e).color(c.error)),
                    None => ui.label(""),
                };
                ui.end_row();
            }
        });
    ui.add_space(6.0);
    let total = instance.map_or(0, |i| i.total);
    ui.label(RichText::new(format!("Log ({total} lines written)")).color(c.dim));
    if lines.is_empty() {
        ui.label(RichText::new("Nothing logged yet.").color(c.faint));
    }
    let sr = live.stats.sample_rate.max(1) as f64;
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
        let r = ui.label(RichText::new(&text).font(mono.clone()).color(colour));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &text));
    }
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
