//! An instrument's skin in its window (M3b/T4): the panel drawn from the instrument's own
//! images in place of the generic panel (`docs/formats/haus-skin.md`).
//!
//! - **Layout.** `ph_analysis::skin::scene` turns the skin and each widget's state into
//!   drawing operations; this module paints them with egui, scaled to the window keeping the
//!   skin's aspect ratio (linear filtering), and draws the app's own knob, fader or button
//!   where a widget has no usable image. The snapshot and the reference images rasterise the
//!   same operations on the CPU ([`picture`]).
//! - **Behaviour.** Knobs and sliders drag like the app's own (vertical, Shift = fine,
//!   double-click resets); menus, switches and buttons behave as on the generic panel. Each
//!   move is one `sampler.control_set` (one undo step, the person's), and each widget has
//!   the same right-click menu (reset, automation clip, MIDI learn, help, CC lane).
//! - **Textures** are decoded and uploaded once per instrument and skin ([`SkinTextures`]),
//!   never per frame, and never on the audio thread.
//! - **Themes.** The skin ignores the theme; the window around it (the toolbar, the letterbox)
//!   follows it.
//! - **Escape hatch.** "Show generic panel" switches to the generic panel, so every control
//!   stays reachable.

use crate::controls_ui;
use crate::core::AppCore;
use crate::hint::{HintExt, MenuChoice};
use crate::theme::Theme;
use crate::widgets::{self, Ctl, Edit};
use egui::{Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use ph_analysis::skin::{Chrome, Image, ImageKey, Op, WidgetState, builtin, scene};
use ph_commands::Request;
use ph_control::UiHint;
use ph_control::skin_view;
use ph_core::{ChannelId, ControlKind, HausInstrument, InstrumentId, Skin, WidgetKind};
use std::collections::BTreeMap;

/// One instrument's skin images, decoded once and uploaded as textures.
pub struct SkinTextures {
    /// What they were loaded for: the skin's files and where they resolve.
    key: String,
    textures: BTreeMap<ImageKey, Tiles>,
    sizes: BTreeMap<ImageKey, (u32, u32)>,
    /// Images that could not be read (missing, too large, not PNG).
    pub warnings: Vec<String>,
}

/// What a cache entry was loaded for: where the files resolve, the files and the built-in
/// images (a skin that gains a built-in image reloads).
fn cache_key(core: &AppCore, inst: &HausInstrument, skin: &Skin) -> String {
    let builtins: std::collections::BTreeSet<&str> = skin
        .images()
        .filter(|i| i.file.is_none())
        .filter_map(|i| i.builtin.map(|b| b.name()))
        .collect();
    format!(
        "{}|{:?}|{:?}|{:?}|{:?}",
        core.paths.project_dir.display(),
        inst.ui_folder,
        inst.folder,
        skin.files(),
        builtins
    )
}

impl SkinTextures {
    /// The images loaded, and the ids of their textures (for tests: they must belong to the
    /// context that paints them).
    pub fn texture_ids(&self) -> Vec<(ImageKey, egui::TextureId)> {
        self.textures
            .iter()
            .flat_map(|(k, tiles)| tiles.iter().map(move |(_, t)| (k.clone(), t.id())))
            .collect()
    }
}

/// An image as textures no larger than the renderer allows: a strip of many frames (or a
/// large background) is cut into tiles, each covering `[x, y, w, h]` of the image.
type Tiles = Vec<([u32; 4], egui::TextureHandle)>;

fn texture(ctx: &egui::Context, name: String, img: &Image) -> Tiles {
    let side = (ctx.input(|i| i.max_texture_side) as u32).clamp(256, 16384);
    let mut out = Vec::new();
    let mut y = 0;
    while y < img.height {
        let th = side.min(img.height - y);
        let mut x = 0;
        while x < img.width {
            let tw = side.min(img.width - x);
            let mut px = Vec::with_capacity((tw * th * 4) as usize);
            for row in y..y + th {
                let i = ((row * img.width + x) * 4) as usize;
                px.extend_from_slice(&img.rgba[i..i + (tw * 4) as usize]);
            }
            let ci = egui::ColorImage::from_rgba_premultiplied([tw as usize, th as usize], &px);
            let h = ctx.load_texture(format!("{name}@{x},{y}"), ci, egui::TextureOptions::LINEAR);
            out.push(([x, y, tw, th], h));
            x += tw;
        }
        y += th;
    }
    out
}

/// The instrument's textures, loading them when the skin's files changed.
fn textures<'a>(
    ctx: &egui::Context,
    core: &'a mut AppCore,
    inst: &HausInstrument,
    skin: &Skin,
) -> &'a SkinTextures {
    let key = cache_key(core, inst, skin);
    let stale = core.skins.get(&inst.id).is_none_or(|t| t.key != key);
    if stale {
        let (images, warnings) = skin_view::load_images(&core.paths.project_dir, inst);
        let mut textures = BTreeMap::new();
        let mut sizes = BTreeMap::new();
        for (f, img) in &images {
            let k = ImageKey::File(f.clone());
            textures.insert(
                k.clone(),
                texture(ctx, format!("skin:{}:{f}", inst.id), img),
            );
            sizes.insert(k, (img.width, img.height));
        }
        for b in skin
            .images()
            .filter(|i| i.file.is_none())
            .filter_map(|i| i.builtin)
        {
            let k = ImageKey::Builtin(b);
            if !textures.contains_key(&k) {
                let img = builtin(b);
                textures.insert(
                    k.clone(),
                    texture(ctx, format!("skin:builtin:{}", b.name()), &img),
                );
                sizes.insert(k, (img.width, img.height));
            }
        }
        core.skins.insert(
            inst.id,
            SkinTextures {
                key,
                textures,
                sizes,
                warnings,
            },
        );
    }
    &core.skins[&inst.id]
}

/// The window chrome of a theme, for pictures.
pub fn chrome(theme: &Theme) -> Chrome {
    let rgb = |c: Color32| ((c.r() as u32) << 16) | ((c.g() as u32) << 8) | c.b() as u32;
    let c = &theme.colors;
    Chrome {
        well: rgb(c.bg0),
        bar: rgb(c.bg1),
        text: rgb(c.text),
        accent: rgb(c.accent),
    }
}

/// The skin as a picture `width` pixels wide, in `theme`'s chrome, every control at its
/// saved value and the active articulation the window shows: the same operations the
/// window paints, rasterised on the CPU (deterministic). For reference images.
pub fn picture(core: &AppCore, inst: &HausInstrument, theme: &Theme, width: u32) -> Option<Image> {
    let skin = inst.skin.as_ref()?;
    let (images, _) = skin_view::load_images(&core.paths.project_dir, inst);
    let active = core
        .sampler
        .get(&inst.id)
        .and_then(|v| crate::sampler_ui::current_articulation(inst, v));
    Some(skin_view::picture(
        &core.project,
        inst,
        skin,
        &images,
        &chrome(theme),
        width,
        active,
    ))
}

fn to_rect(r: [f32; 4], origin: Pos2, s: f32) -> Rect {
    Rect::from_min_size(
        origin + Vec2::new(r[0] * s, r[1] * s),
        Vec2::new(r[2] * s, r[3] * s),
    )
}

fn color(c: ph_core::SkinColor) -> Color32 {
    crate::theme::skin_color(c.0)
}

/// The "Show generic panel" toggle and the skin's warnings, above the panel.
pub fn toolbar(
    ui: &mut Ui,
    core: &AppCore,
    inst: &HausInstrument,
    generic: &mut bool,
    theme: &Theme,
) {
    ui.horizontal(|ui| {
        if widgets::toggle(
            ui,
            *generic,
            "Show generic panel",
            theme.colors.accent,
            theme,
        )
        .clicked()
        {
            *generic = !*generic;
        }
        let mut w = ph_core::skin_warnings(inst);
        if let Some(t) = core.skins.get(&inst.id) {
            w.extend(t.warnings.iter().cloned());
        }
        if !w.is_empty() {
            let label = format!(
                "{} skin {}",
                w.len(),
                if w.len() == 1 { "warning" } else { "warnings" }
            );
            ui.label(widgets::caption(theme, &label).color(theme.colors.warn))
                .on_hover_text(w.join("\n"));
        }
    });
}

/// The skin of `inst`, played on channel `ch`, filling the space left in `ui`.
pub fn panel(
    ui: &mut Ui,
    core: &mut AppCore,
    inst: &HausInstrument,
    ch: ChannelId,
    active: Option<ph_core::ArticulationId>,
    theme: &Theme,
) {
    let Some(skin) = inst.skin.as_ref() else {
        return;
    };
    let avail = ui.available_size();
    let h_max = avail.y.max(160.0);
    let s = (avail.x / skin.width).min(h_max / skin.height).max(0.05);
    let size = Vec2::new(skin.width * s, skin.height * s);
    let (outer, _) = ui.allocate_exact_size(Vec2::new(avail.x, size.y), Sense::hover());
    let origin = Pos2::new(outer.center().x - size.x / 2.0, outer.top()).floor();
    let panel = Rect::from_min_size(origin, size);
    let (sizes, tex) = {
        let t = textures(&ui.ctx().clone(), core, inst, skin);
        (t.sizes.clone(), t.textures.clone())
    };
    // interact first, so the pictures show this frame's hover, press and value
    let mut states = Vec::with_capacity(skin.widgets.len());
    let mut reqs: Vec<Request> = Vec::new();
    for (n, w) in skin.widgets.iter().enumerate() {
        let mut st = skin_view::widget_state(inst, w, None);
        if st.bound && w.kind.drives_control() {
            let r = to_rect([w.x, w.y, w.width, w.height], origin, s).intersect(panel);
            if r.width() > 0.0 && r.height() > 0.0 {
                interact(ui, inst, ch, n, w, r, &mut st, &mut reqs);
            }
        }
        states.push(st);
    }
    let keys = skin_view::key_info(&core.project, inst, active);
    let size_of = |k: &ImageKey| sizes.get(k).copied();
    let ops = scene(skin, &states, &size_of, &keys);
    let p = ui.painter_at(panel);
    for op in &ops {
        paint(&p, op, origin, s, &tex, theme);
    }
    for r in reqs {
        core.send(r);
    }
    controls_ui::take_lane_request(ui, core);
}

fn paint(
    p: &egui::Painter,
    op: &Op,
    origin: Pos2,
    s: f32,
    tex: &BTreeMap<ImageKey, Tiles>,
    theme: &Theme,
) {
    match op {
        Op::Fill { rect, color: c } => {
            p.rect_filled(to_rect(*rect, origin, s), CornerRadius::ZERO, color(*c));
        }
        Op::Frame {
            rect,
            color: c,
            width,
        } => {
            p.rect_stroke(
                to_rect(*rect, origin, s),
                CornerRadius::ZERO,
                Stroke::new((width * s).max(1.0), color(*c)),
                StrokeKind::Inside,
            );
        }
        Op::Image { key, src, dst } => {
            let Some(tiles) = tex.get(key) else {
                return;
            };
            let d = to_rect(*dst, origin, s);
            let (sx0, sy0) = (src[0] as f32, src[1] as f32);
            let (sw, sh) = (src[2].max(1) as f32, src[3].max(1) as f32);
            for ([tx, ty, tw, th], t) in tiles {
                // the part of the source rectangle this tile holds
                let x0 = sx0.max(*tx as f32);
                let y0 = sy0.max(*ty as f32);
                let x1 = (sx0 + sw).min((tx + tw) as f32);
                let y1 = (sy0 + sh).min((ty + th) as f32);
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                let uv = Rect::from_min_max(
                    Pos2::new(
                        (x0 - *tx as f32) / *tw as f32,
                        (y0 - *ty as f32) / *th as f32,
                    ),
                    Pos2::new(
                        (x1 - *tx as f32) / *tw as f32,
                        (y1 - *ty as f32) / *th as f32,
                    ),
                );
                let at = |x: f32, y: f32| {
                    Pos2::new(
                        d.left() + (x - sx0) / sw * d.width(),
                        d.top() + (y - sy0) / sh * d.height(),
                    )
                };
                p.image(
                    t.id(),
                    Rect::from_min_max(at(x0, y0), at(x1, y1)),
                    uv,
                    crate::theme::picture_tint(1.0),
                );
            }
        }
        Op::Text {
            rect,
            text,
            size,
            color: c,
            align,
        } => {
            let r = to_rect(*rect, origin, s);
            let (anchor, pos) = match align {
                ph_core::TextAlign::Left => (
                    egui::Align2::LEFT_CENTER,
                    Pos2::new(r.left() + 2.0, r.center().y),
                ),
                ph_core::TextAlign::Center => (egui::Align2::CENTER_CENTER, r.center()),
                ph_core::TextAlign::Right => (
                    egui::Align2::RIGHT_CENTER,
                    Pos2::new(r.right() - 2.0, r.center().y),
                ),
            };
            p.text(
                pos,
                anchor,
                text,
                FontId::proportional((size * s).max(6.0)),
                color(*c),
            );
        }
        Op::Fallback {
            kind, rect, norm, ..
        } => {
            let r = to_rect(*rect, origin, s);
            match kind {
                WidgetKind::Knob => {
                    let d = r.width().min(r.height());
                    let kr = Rect::from_center_size(r.center(), Vec2::splat(d));
                    widgets::paint_knob(p, kr, *norm, false, 0.0, false, false, false, theme);
                }
                WidgetKind::Slider => {
                    let c = &theme.colors;
                    let track =
                        Rect::from_center_size(r.center(), Vec2::new(6.0, r.height() - 8.0));
                    p.rect_filled(track, CornerRadius::same(3), c.bg0);
                    let y = track.bottom() - track.height() * norm.clamp(0.0, 1.0);
                    let cap = Rect::from_center_size(
                        Pos2::new(r.center().x, y),
                        Vec2::new(r.width().min(28.0), 10.0),
                    );
                    p.rect_filled(cap, CornerRadius::same(2), c.bg4);
                    p.rect_stroke(
                        cap,
                        CornerRadius::same(2),
                        Stroke::new(1.0, c.accent),
                        StrokeKind::Inside,
                    );
                }
                _ => {
                    let c = &theme.colors;
                    let on = *norm > 0.5;
                    p.rect_filled(r, CornerRadius::same(3), if on { c.accent } else { c.bg3 });
                    p.rect_stroke(
                        r,
                        CornerRadius::same(3),
                        Stroke::new(1.0, c.line),
                        StrokeKind::Inside,
                    );
                }
            }
        }
    }
}

/// A skinned widget's behaviour over `r`: what it does to its control, and its hover and
/// press for the picture.
#[allow(clippy::too_many_arguments)]
fn interact(
    ui: &mut Ui,
    inst: &HausInstrument,
    ch: ChannelId,
    n: usize,
    w: &ph_core::SkinWidget,
    r: Rect,
    st: &mut WidgetState,
    reqs: &mut Vec<Request>,
) {
    let Some(c) = w.control.as_deref().and_then(|n| inst.control_named(n)) else {
        return;
    };
    let iid: InstrumentId = inst.id;
    let name = if c.label.is_empty() {
        c.name.as_str()
    } else {
        c.label.as_str()
    };
    let id = Id::new(("skin_widget", iid, n));
    let t = controls_ui::target(ch, c.id);
    let (lo, hi, def) = (c.min as f64, c.max as f64, c.default as f64);
    let norm = |v: f64| {
        if hi > lo {
            ((v - lo) / (hi - lo)) as f32
        } else {
            0.0
        }
    };
    match w.kind {
        WidgetKind::Knob | WidgetKind::Slider => {
            let fmt = |v: f64| controls_ui::format(c, v);
            let cc = c.cc;
            let entries = move |ui: &mut Ui| controls_ui::lane_entry(ui, ch, cc);
            let ctl = Ctl::new(name, &fmt).target(t.clone()).menu(&entries);
            let pixels = if w.kind == WidgetKind::Knob {
                160.0
            } else {
                r.height() as f64
            };
            let (resp, edit, shown) =
                widgets::drag_area(ui, id, r, c.value as f64, lo, hi, def, pixels, &ctl);
            st.norm = norm(shown).clamp(0.0, 1.0);
            st.value = (shown - lo) as f32;
            st.value_text = controls_ui::format(c, shown);
            st.hover = resp.hovered();
            st.pressed = resp.dragged();
            if let Edit::Commit(v) = edit {
                reqs.push(if v == def {
                    controls_ui::reset(iid, c.id)
                } else {
                    controls_ui::set(iid, c.id, v)
                });
            }
        }
        WidgetKind::Menu => {
            let (v, _) = controls_ui::shown(ui, &t, c.value as f64);
            let i = v.round().max(0.0) as usize;
            let current = c.display.labels.get(i).map_or("—", String::as_str);
            let named = format!("{name}: {current}");
            let resp = ui.interact(r, id, Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, &named)
            });
            let resp = resp.hint(&named, "", "click to choose");
            let mut pick = None;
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
            if controls_ui::menu(&resp, ch, c, &t, v, &uh) == MenuChoice::Reset {
                reqs.push(controls_ui::reset(iid, c.id));
            }
            if let Some(k) = pick {
                reqs.push(controls_ui::set(iid, c.id, k as f64));
            }
            st.value = i as f32;
            st.norm = norm(v);
            st.hover = resp.hovered();
            st.pressed = resp.is_pointer_button_down_on();
        }
        WidgetKind::Switch | WidgetKind::Button => {
            let (v, _) = controls_ui::shown(ui, &t, c.value as f64);
            let on = v > (lo + hi) * 0.5;
            let momentary = w.kind == WidgetKind::Button || c.kind == ControlKind::Button;
            let resp = ui.interact(r, id, Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, name)
            });
            let gestures = if momentary {
                "hold to press"
            } else {
                "click to toggle"
            };
            let resp = resp.hint(name, if on { "on" } else { "off" }, gestures);
            let uh = UiHint {
                name: name.into(),
                value: if on { "on" } else { "off" }.into(),
                gestures: gestures.into(),
            };
            if controls_ui::menu(&resp, ch, c, &t, v, &uh) == MenuChoice::Reset {
                reqs.push(controls_ui::reset(iid, c.id));
            } else if momentary {
                let down =
                    resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
                let was: bool = ui.data(|d| d.get_temp(id).unwrap_or(false));
                if down != was {
                    ui.data_mut(|d| d.insert_temp(id, down));
                    reqs.push(controls_ui::set(iid, c.id, if down { hi } else { lo }));
                }
            } else if resp.clicked() {
                reqs.push(controls_ui::set(iid, c.id, if on { lo } else { hi }));
            }
            st.norm = if on { 1.0 } else { 0.0 };
            st.value = if on { 1.0 } else { 0.0 };
            if c.kind == ControlKind::Menu {
                st.value = (v - lo) as f32;
            }
            st.hover = resp.hovered();
            st.pressed = resp.is_pointer_button_down_on();
        }
        _ => {}
    }
}
