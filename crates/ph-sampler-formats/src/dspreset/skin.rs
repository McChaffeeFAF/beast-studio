//! DecentSampler `<ui>` drawn from its own images (M3b/T4, `docs/formats/dspreset.md` §5.2).
//!
//! The panel becomes a [`Skin`]: the `<ui>` size, `bgColor` and `bgImage`; knobs and
//! sliders with their KnobMan strips (`customSkinImage`, `customSkinNumFrames`,
//! `customSkinImageOrientation`, `customSkinHoverImage`); image buttons with one image per
//! state (`mainImage`, `hoverImage`, `clickImage`); text buttons and menus with their text;
//! labels; still images and the first frame of a `multiFrameImage`; and the player's keyboard
//! under the panel, with the `<keyboard><color>` ranges. Each control widget names the
//! control T2 made for its element. Images are copied into the instrument's `ui/` folder
//! under their path in the preset's folder (`ui/<path>`); paths outside the preset's folder
//! are refused. Everything not drawn is in the report as `ui:skin:<element>`.

use super::Notes;
use super::xml::Element;
use crate::{ImportedSample, SampleSource};
use ph_core::*;
use std::path::Path;

/// DecentSampler's default panel size when `<ui>` gives none [S, DS-UI: the guide's
/// recommended size].
const DEFAULT_W: f32 = 812.0;
const DEFAULT_H: f32 = 375.0;
/// The keyboard drawn under the panel, as the player draws one [PH].
const KEYBOARD_H: f32 = 80.0;

struct Cx<'a> {
    dir: Option<&'a Path>,
    files: Vec<ImportedSample>,
    notes: &'a mut Notes,
}

impl Cx<'_> {
    /// The `ui/...` name of a preset image, copied into the instrument; `None` (and a note)
    /// for a path outside the preset's folder or a file that is not there.
    fn image(&mut self, element: &str, path: &str) -> Option<String> {
        let rel = path.trim().replace('\\', "/");
        let rel = rel.trim_start_matches("./");
        let parts: Vec<&str> = rel
            .split('/')
            .filter(|p| !p.is_empty() && *p != ".")
            .collect();
        let outside =
            rel.starts_with('/') || rel.contains(':') || parts.is_empty() || parts.contains(&"..");
        if outside {
            self.notes.skip(
                format!("ui:skin:{element}"),
                format!(
                    "image {path:?} lies outside the preset's folder; the app's own widget is drawn"
                ),
            );
            return None;
        }
        let name = format!("ui/{}", parts.join("/"));
        if let Some(f) = self.files.iter().find(|f| f.name == name) {
            return Some(f.name.clone());
        }
        let Some(dir) = self.dir else {
            self.notes.skip(
                format!("ui:skin:{element}"),
                "the preset was read without its folder, so its images are not copied",
            );
            return None;
        };
        let Some(file) = super::resolve_rel(dir, &parts.join("/")) else {
            self.notes.skip(
                format!("ui:skin:{element}"),
                format!("image {path} is missing; the app's own widget is drawn"),
            );
            return None;
        };
        let size = std::fs::metadata(&file)
            .map(|m| m.len())
            .unwrap_or(u64::MAX);
        if size > MAX_SKIN_IMAGE_BYTES {
            self.notes.skip(
                format!("ui:skin:{element}"),
                format!("image {path} is larger than 16 MiB"),
            );
            return None;
        }
        let ext = file
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if ext != "png" {
            self.notes.approx(
                format!("ui:skin:image.{ext}"),
                "only PNG images are drawn; the file is kept and the app's own widget shows in its place",
            );
        }
        self.files.push(ImportedSample {
            name: name.clone(),
            source: SampleSource::File(file),
        });
        Some(name)
    }

    fn skip(&mut self, element: &str, why: &str) {
        self.notes
            .skip(format!("ui:skin:{element}"), why.to_string());
    }
}

fn num(e: &Element, k: &str) -> Option<f32> {
    e.attr(k)
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
}

fn color(e: &Element, k: &str) -> Option<SkinColor> {
    e.attr(k).and_then(SkinColor::parse)
}

fn align(e: &Element, default: TextAlign) -> TextAlign {
    match e.attr("hAlign").map(str::trim) {
        Some("left") => TextAlign::Left,
        Some("right") => TextAlign::Right,
        Some("center") => TextAlign::Center,
        _ => default,
    }
}

fn widget(kind: WidgetKind, e: &Element) -> SkinWidget {
    SkinWidget::new(
        kind,
        num(e, "x").unwrap_or(0.0),
        num(e, "y").unwrap_or(0.0),
        num(e, "width").unwrap_or(0.0).max(0.0),
        num(e, "height").unwrap_or(0.0).max(0.0),
    )
}

fn text_style(w: &mut SkinWidget, e: &Element, size_default: f32) {
    w.text_size = Some(num(e, "textSize").unwrap_or(size_default).clamp(1.0, 512.0));
    w.text_color = color(e, "textColor");
}

/// The skin of `<ui>`, and the image files it uses. `controls` names the control each
/// control element became (`ui::controls_from_ui`). `None` without a `<ui>`.
pub(super) fn skin_from_ui(
    root: &Element,
    controls: &[Option<String>],
    inst: &HausInstrument,
    dir: Option<&Path>,
    notes: &mut Notes,
) -> Option<(Skin, Vec<ImportedSample>)> {
    let ui = root.child("ui")?;
    let mut cx = Cx {
        dir,
        files: Vec::new(),
        notes,
    };
    let w = num(ui, "width")
        .filter(|v| *v >= 1.0)
        .unwrap_or(DEFAULT_W)
        .min(MAX_SKIN_SIDE);
    let h = num(ui, "height")
        .filter(|v| *v >= 1.0)
        .unwrap_or(DEFAULT_H)
        .min(MAX_SKIN_SIDE - KEYBOARD_H);
    let mut skin = Skin::new(w, h + KEYBOARD_H);
    skin.background_color = color(ui, "bgColor").or(Some(SkinColor::rgb(0)));
    if let Some(p) = ui.attr("bgImage")
        && let Some(f) = cx.image("bgImage", p)
    {
        skin.background = Some(SkinImage::file(&f));
    }
    if ui.attr("coverArt").is_some() {
        cx.skip("coverArt", "cover art is not shown");
    }
    let mut ci = 0usize;
    for tab in ui.children_named("tab") {
        for e in tab.elements() {
            if skin.widgets.len() >= MAX_SKIN_WIDGETS - 1 {
                cx.skip(&e.name, "more widgets than a skin holds (512)");
                continue;
            }
            match e.name.as_str() {
                "labeled-knob" | "control" | "menu" | "button" => {
                    let name = controls.get(ci).cloned().flatten();
                    ci += 1;
                    let Some(name) = name else {
                        cx.skip(&e.name, "its control was skipped, so it is not drawn");
                        continue;
                    };
                    let Some(c) = inst.control_named(&name) else {
                        continue;
                    };
                    control_widgets(&mut skin, &mut cx, e, c);
                }
                "label" => {
                    let mut wd = widget(WidgetKind::Label, e);
                    wd.text = e
                        .attr("text")
                        .map(|t| t.chars().take(MAX_SKIN_TEXT).collect());
                    text_style(&mut wd, e, 12.0);
                    wd.align = Some(align(e, TextAlign::Center));
                    if e.attr("outlineColor").is_some() || e.attr("outlineWidth").is_some() {
                        cx.notes
                            .approx("ui:skin:label.outline", "text outlines are not drawn");
                    }
                    if e.attr("orientation").is_some_and(|o| o != "horizontal") {
                        cx.notes.approx(
                            "ui:skin:label.orientation",
                            "vertical text is drawn horizontally",
                        );
                    }
                    skin.widgets.push(wd);
                }
                "image" | "multiFrameImage" => {
                    let Some(f) = e.attr("path").and_then(|p| cx.image(&e.name, p)) else {
                        continue;
                    };
                    let mut img = SkinImage::file(&f);
                    if e.name == "multiFrameImage" {
                        img.frames = num(e, "numFrames")
                            .map_or(1, |n| n.round().clamp(1.0, MAX_STRIP_FRAMES as f32) as u32);
                        if e.attr("sourceFormat") == Some("horizontal_image_strip") {
                            img.orientation = StripOrientation::Horizontal;
                        }
                        cx.notes.approx(
                            "ui:skin:multiFrameImage",
                            "an animated image shows its first frame",
                        );
                    } else if e.attr("aspectRatioMode") != Some("stretch") {
                        cx.notes.approx(
                            "ui:skin:image.aspectRatioMode",
                            "images are stretched to their box (preserve is not kept)",
                        );
                    }
                    skin.widgets
                        .push(widget(WidgetKind::Image, e).with_image(img));
                }
                other => cx.skip(other, "this element is not drawn"),
            }
        }
    }
    // the player's keyboard, under the panel
    let mut kb = SkinWidget::new(WidgetKind::Keyboard, 0.0, h, w, KEYBOARD_H);
    if let Some(k) = ui.child("keyboard") {
        for c in k.children_named("color") {
            let key = |a: &str| {
                num(c, a)
                    .filter(|v| (0.0..=127.0).contains(v))
                    .map(|v| v as u8)
            };
            if let (Some(lo), Some(hi), Some(col)) =
                (key("loNote"), key("hiNote"), color(c, "color"))
                && lo <= hi
                && kb.colors.len() < MAX_KEY_COLORS
            {
                // overlaid on the white keys at 75% transparency [S, DS-UI]
                let a = (col.alpha() as u32 / 4) << 24;
                kb.colors.push(KeyColor {
                    lo,
                    hi,
                    color: SkinColor(a | (col.0 & 0x00ff_ffff)),
                });
            }
        }
        if k.attr("centerNote").is_some() {
            cx.notes.approx(
                "ui:skin:keyboard.centerNote",
                "the keyboard shows the playable range and keyswitches, not a centred octave span",
            );
        }
    }
    skin.widgets.push(kb);
    if validate_skin(&skin).is_err() {
        cx.skip(
            "ui",
            "the panel could not be built; the generic panel is shown",
        );
        return None;
    }
    Some((skin, cx.files))
}

fn control_widgets(skin: &mut Skin, cx: &mut Cx, e: &Element, c: &Control) {
    let kind = match c.kind {
        ControlKind::Knob => WidgetKind::Knob,
        ControlKind::Slider => WidgetKind::Slider,
        ControlKind::Menu => WidgetKind::Menu,
        ControlKind::Switch => WidgetKind::Switch,
        ControlKind::Button => WidgetKind::Button,
        ControlKind::Label => WidgetKind::Label,
    };
    let mut w = widget(kind, e).with_control(&c.name);
    match e.name.as_str() {
        "labeled-knob" | "control" => {
            let style = e.attr("style").unwrap_or("");
            let show_label = match e.attr("showLabel") {
                Some(v) => v == "true",
                None => e.name == "labeled-knob",
            };
            if style.starts_with("custom_skin")
                && let Some(p) = e.attr("customSkinImage")
                && let Some(f) = cx.image(&e.name, p)
            {
                let frames = num(e, "customSkinNumFrames")
                    .map_or(1, |n| n.round().clamp(1.0, MAX_STRIP_FRAMES as f32) as u32);
                let orient = if e.attr("customSkinImageOrientation") == Some("horizontal") {
                    StripOrientation::Horizontal
                } else {
                    StripOrientation::Vertical
                };
                w.image = Some(SkinImage::strip(&f, frames, orient));
                if let Some(hp) = e.attr("customSkinHoverImage")
                    && let Some(hf) = cx.image(&e.name, hp)
                {
                    w.hover = Some(SkinImage::strip(&hf, frames, orient));
                }
            } else if !style.starts_with("custom_skin") {
                cx.notes.approx(
                    format!("ui:skin:{}.style", e.name),
                    "knobs and sliders without a custom skin are drawn as the app's own",
                );
            }
            if show_label {
                // the label under the knob, inside its box [PH]
                let size = num(e, "textSize").unwrap_or(12.0).clamp(1.0, 512.0);
                let lh = (size + 4.0).min(w.height * 0.5);
                let mut l =
                    SkinWidget::new(WidgetKind::Label, w.x, w.y + w.height - lh, w.width, lh);
                l.control = None;
                l.text = Some(
                    e.attr("label")
                        .unwrap_or(if c.label.is_empty() {
                            &c.name
                        } else {
                            &c.label
                        })
                        .chars()
                        .take(MAX_SKIN_TEXT)
                        .collect(),
                );
                text_style(&mut l, e, 12.0);
                w.height -= lh;
                skin.widgets.push(w);
                skin.widgets.push(l);
                return;
            }
        }
        "menu" => {
            let size = (w.height * 0.6).clamp(1.0, 16.0);
            text_style(&mut w, e, size);
            w.background_color = color(e, "backgroundColor");
            w.align = Some(align(e, TextAlign::Left));
        }
        "button" => {
            let states: Vec<&Element> = e.children_named("state").collect();
            if e.attr("style") == Some("image") {
                let pick = |cx: &mut Cx, s: &Element, k: &str| {
                    s.attr(k)
                        .or_else(|| e.attr(k))
                        .and_then(|p| cx.image("button", p))
                };
                let mut imgs = Vec::new();
                for s in &states {
                    match pick(cx, s, "mainImage") {
                        Some(f) => imgs.push(SkinImage::file(&f)),
                        None => {
                            imgs.clear();
                            break;
                        }
                    }
                }
                if let Some(s0) = states.first() {
                    w.hover = pick(cx, s0, "hoverImage").map(|f| SkinImage::file(&f));
                    w.pressed = pick(cx, s0, "clickImage").map(|f| SkinImage::file(&f));
                    if states.len() > 1 && (w.hover.is_some() || w.pressed.is_some()) {
                        cx.notes.approx(
                            "ui:skin:button.hoverImage",
                            "a button's hover and click images are its first state's, shown on the first state only",
                        );
                    }
                }
                w.states = imgs;
            } else {
                // a menu control shows its current item; a switch has no item names, so
                // its caption lists both states
                if c.kind == ControlKind::Switch {
                    let names: Vec<&str> = states.iter().filter_map(|s| s.attr("name")).collect();
                    if !names.is_empty() {
                        w.text = Some(names.join(" / ").chars().take(MAX_SKIN_TEXT).collect());
                        cx.notes.approx(
                            "ui:skin:button.state",
                            "a two-state text button shows both state names, the lit one marked by colour",
                        );
                    }
                }
                text_style(&mut w, e, 12.0);
            }
        }
        _ => {}
    }
    skin.widgets.push(w);
}
