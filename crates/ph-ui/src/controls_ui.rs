//! An instrument's controls on the sampler's generic panel (M3b/T2).
//!
//! Each [`Control`] is drawn with the app's own widgets: knobs, sliders (the fader), menus,
//! switches and momentary buttons, in whichever theme is active. Moving one sends
//! `sampler.control_set` (one undo step, attributed to the person), the same command an agent
//! uses. Its right-click menu has the shared entries (reset, "Create automation clip" for the
//! channel parameter `ctl.<id>`, MIDI learn, help) and "Show CC n lane", which opens the
//! piano roll's controller lane of the control's learned CC on this channel. While a clip
//! automates a control and the song plays, the control follows the automated value.

use crate::core::{AppCore, PanelAction, ToastKind};
use crate::hint::{self, HintExt, MenuChoice};
use crate::theme::Theme;
use crate::widgets::{self, Ctl};
use crate::workspace::WindowId;
use egui::{Id, Ui};
use ph_commands::Request;
use ph_control::UiHint;
use ph_core::{
    ChannelId, Control, ControlId, ControlKind, ControlUnit, Controller, HausInstrument,
    InstrumentId, ParamPath, control_param_id,
};
use serde_json::json;

/// "Show CC n lane" was chosen: the channel and controller.
#[derive(Clone, Copy)]
struct LaneRequest(ChannelId, u8);

fn lane_key() -> Id {
    Id::new("controls_ui_lane")
}

/// `sampler.control_set` moving a control to `value` (the command clamps and snaps it).
pub fn set(inst: InstrumentId, control: ControlId, value: f64) -> Request {
    Request::new(
        "sampler.control_set",
        json!({ "instrument": inst, "control": control, "value": value }),
    )
}

/// `sampler.control_set` returning a control to its default.
pub fn reset(inst: InstrumentId, control: ControlId) -> Request {
    Request::new(
        "sampler.control_set",
        json!({ "instrument": inst, "control": control, "reset": true }),
    )
}

/// The automation target of a control on a channel: channel parameter `ctl.<id>`.
pub fn target(ch: ChannelId, control: ControlId) -> ParamPath {
    ParamPath::ChannelParam(ch, control_param_id(control))
}

/// The control's value in its unit, as the panel shows it.
pub fn format(c: &Control, v: f64) -> String {
    let v = match c.display.steps {
        Some(n) if n >= 2 => c.snap(v as f32) as f64,
        _ => v,
    };
    match c.display.unit {
        ControlUnit::None => format!("{v:.2}"),
        ControlUnit::Db => format!("{v:.1} dB"),
        ControlUnit::Percent if c.max <= 1.0 => format!("{:.0}%", v * 100.0),
        ControlUnit::Percent => format!("{v:.0}%"),
        ControlUnit::Seconds => format!("{v:.2} s"),
        ControlUnit::Milliseconds => format!("{v:.0} ms"),
        ControlUnit::Hz if v >= 1000.0 => format!("{:.2} kHz", v / 1000.0),
        ControlUnit::Hz => format!("{v:.0} Hz"),
        ControlUnit::Semitones => format!("{v:+.1} st"),
        ControlUnit::Cents => format!("{v:+.0} ct"),
        ControlUnit::Pan => widgets::fmt_pan(v),
    }
}

/// The controls section of the generic panel. Draws nothing for an instrument without
/// controls.
pub fn panel(ui: &mut Ui, core: &mut AppCore, inst: &HausInstrument, ch: ChannelId, theme: &Theme) {
    if inst.controls.is_empty() {
        return;
    }
    ui.add_space(8.0);
    widgets::section_label(ui, "Controls", theme);
    let mut reqs = Vec::new();
    let row = egui::Layout::left_to_right(egui::Align::TOP).with_main_wrap(true);
    ui.with_layout(row, |ui| {
        for c in inst.controls.values() {
            if let Some(r) = control(ui, inst.id, ch, c, theme) {
                reqs.push(r);
            }
        }
    });
    for r in reqs {
        core.send(r);
    }
    take_lane_request(ui, core);
}

/// Opens the controller lane a control's right-click menu asked for this frame, if any.
pub(crate) fn take_lane_request(ui: &Ui, core: &mut AppCore) {
    let lane = ui.ctx().data_mut(|d| {
        let r = d.get_temp::<LaneRequest>(lane_key());
        d.remove::<LaneRequest>(lane_key());
        r
    });
    if let Some(LaneRequest(ch, cc)) = lane {
        show_lane(core, ch, cc);
    }
}

/// Opens the piano roll on the channel's controller lane for `cc`.
fn show_lane(core: &mut AppCore, ch: ChannelId, cc: u8) {
    let Some(pattern) = core.sel.pattern else {
        core.toast(
            ToastKind::Info,
            "Add a pattern first: controller lanes live in patterns",
        );
        return;
    };
    core.sel.channel = Some(ch);
    core.roll.focus(pattern, ch);
    core.roll.lane.kind = crate::piano_roll::lanes::LaneKind::Controller(Controller::Cc(cc));
    core.roll.lane.open = true;
    core.window_requests
        .push((WindowId::PianoRoll, PanelAction::Open));
}

/// The lane entry of a control's right-click menu.
pub(crate) fn lane_entry(ui: &mut Ui, ch: ChannelId, cc: Option<u8>) {
    match cc {
        Some(n) => {
            let label = format!("Show CC {n} lane");
            if widgets::menu_item(ui, &label, "").clicked() {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(lane_key(), LaneRequest(ch, n)));
                ui.close();
            }
        }
        None => {
            let label = "Show controller lane";
            let r = ui.add_enabled(false, egui::Button::new(crate::theme::caps(label)));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, false, label));
            r.on_disabled_hover_text("This control has no learned MIDI controller (cc)");
        }
    }
}

/// The value to show: the automated one while a clip drives the control and the song plays.
pub(crate) fn shown(ui: &Ui, t: &ParamPath, value: f64) -> (f64, bool) {
    let st = crate::automation::knob_state(ui.ctx(), t);
    (st.value.unwrap_or(value), st.automated)
}

/// The right-click menu of a menu, switch or button: lane, then the shared entries.
pub(crate) fn menu(
    resp: &egui::Response,
    ch: ChannelId,
    c: &Control,
    t: &ParamPath,
    v: f64,
    uh: &UiHint,
) -> MenuChoice {
    let mut choice = MenuChoice::None;
    resp.context_menu(|ui| {
        lane_entry(ui, ch, c.cc);
        ui.separator();
        choice = hint::standard_entries_auto(ui, true, uh, Some((t, v)));
    });
    choice
}

fn control(
    ui: &mut Ui,
    inst: InstrumentId,
    ch: ChannelId,
    c: &Control,
    theme: &Theme,
) -> Option<Request> {
    let name = if c.label.is_empty() {
        c.name.as_str()
    } else {
        c.label.as_str()
    };
    let id = Id::new(("inst_control", inst, c.id));
    let t = target(ch, c.id);
    let (lo, hi, def) = (c.min as f64, c.max as f64, c.default as f64);
    let mut out = None;
    match c.kind {
        ControlKind::Label => {
            ui.label(widgets::caption(theme, name));
        }
        ControlKind::Knob | ControlKind::Slider => {
            let fmt = |v: f64| format(c, v);
            let cc = c.cc;
            let entries = move |ui: &mut Ui| lane_entry(ui, ch, cc);
            let ctl = Ctl::new(name, &fmt).target(t.clone()).menu(&entries);
            ui.vertical(|ui| {
                ui.set_width(64.0);
                let (_, edit) = if c.kind == ControlKind::Knob {
                    widgets::knob(ui, id, c.value as f64, lo, hi, def, 38.0, theme, &ctl)
                } else {
                    widgets::fader(
                        ui,
                        id,
                        c.value as f64,
                        lo,
                        hi,
                        def,
                        egui::vec2(26.0, 96.0),
                        theme,
                        &ctl,
                        &[],
                    )
                };
                ui.label(widgets::caption(theme, name));
                out = edit.commit().map(|v| {
                    if v == def {
                        reset(inst, c.id)
                    } else {
                        set(inst, c.id, v)
                    }
                });
            });
        }
        ControlKind::Menu => {
            let (v, _) = shown(ui, &t, c.value as f64);
            let i = v.round().max(0.0) as usize;
            let current = c.display.labels.get(i).map_or("—", String::as_str);
            ui.vertical(|ui| {
                let mut pick = None;
                let face = crate::theme::caps(current);
                // the accessible name carries the choice: "Mode: Soft"
                let named = format!("{name}: {current}");
                // a button and a popup of its own id: the right-click menu uses the
                // response's default popup id, which would close a menu sharing it
                let resp = ui.add(egui::Button::new(face));
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, &named)
                });
                let resp = resp.hint(&named, "", "click to choose");
                egui::Popup::menu(&resp).id(id.with("choices")).show(|ui| {
                    for (k, l) in c.display.labels.iter().enumerate() {
                        if widgets::menu_item(ui, l, "").clicked() {
                            pick = Some(k);
                            ui.close();
                        }
                    }
                });
                let uh = UiHint {
                    name: name.into(),
                    value: current.into(),
                    gestures: "click to choose".into(),
                };
                if menu(&resp, ch, c, &t, v, &uh) == MenuChoice::Reset {
                    out = Some(reset(inst, c.id));
                }
                ui.label(widgets::caption(theme, name));
                if let Some(k) = pick {
                    out = Some(set(inst, c.id, k as f64));
                }
            });
        }
        ControlKind::Switch => {
            let (v, _) = shown(ui, &t, c.value as f64);
            let on = v > (lo + hi) * 0.5;
            let resp = widgets::toggle(ui, on, name, theme.colors.accent, theme);
            let uh = UiHint {
                name: name.into(),
                value: if on { "on" } else { "off" }.into(),
                gestures: "click to toggle".into(),
            };
            if menu(&resp, ch, c, &t, v, &uh) == MenuChoice::Reset {
                out = Some(reset(inst, c.id));
            } else if resp.clicked() {
                out = Some(set(inst, c.id, if on { lo } else { hi }));
            }
        }
        ControlKind::Button => {
            // momentary: its high value while held, its low value once let go
            let (v, _) = shown(ui, &t, c.value as f64);
            let held = v > (lo + hi) * 0.5;
            let resp = widgets::toggle(ui, held, name, theme.colors.accent, theme).hint(
                name,
                "",
                "hold to press",
            );
            let uh = UiHint {
                name: name.into(),
                value: if held { "pressed" } else { "" }.into(),
                gestures: "hold to press".into(),
            };
            let down = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
            let was: bool = ui.data(|d| d.get_temp(id).unwrap_or(false));
            if down != was {
                ui.data_mut(|d| d.insert_temp(id, down));
                out = Some(set(inst, c.id, if down { hi } else { lo }));
            }
            if menu(&resp, ch, c, &t, v, &uh) == MenuChoice::Reset {
                out = Some(reset(inst, c.id));
            }
        }
    }
    out
}
