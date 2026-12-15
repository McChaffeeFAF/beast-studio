//! Skins for agents and for the UI's pictures (M3b/T4): what each skin widget shows, the
//! keyboard's colours from the playing guide, the images read from disk once, the `skin`
//! snapshot and the per-control `skin` field of `get_state { view: controls }`.

use ph_analysis::skin::{Chrome, Image, ImageKey, KeyInfo, WidgetState, decode_png, render, scene};
use ph_core::{
    ArticulationId, ArticulationTrigger, ControlKind, HausInstrument, MAX_SKIN_BYTES, Project,
    Skin, SkinWidget, WidgetKind,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The window chrome of each built-in theme (`bg0`, `bg1`, `text`, `accent` of
/// `crates/ph-ui/themes/*.toml`; a ph-ui test keeps them equal).
pub const CHROMES: [(&str, Chrome); 3] = [
    (
        "neon-red",
        Chrome {
            well: 0x0d0a0c,
            bar: 0x101010,
            text: 0xf4f4f6,
            accent: 0xff3b5c,
        },
    ),
    (
        "neon-slate",
        Chrome {
            well: 0x0b1016,
            bar: 0x111820,
            text: 0xdbe7f3,
            accent: 0x38c6ff,
        },
    ),
    (
        "red-line",
        Chrome {
            well: 0x110b0e,
            bar: 0x181015,
            text: 0xf1dfe4,
            accent: 0xff3b5c,
        },
    ),
];

/// The chrome of theme `id`.
pub fn chrome(id: &str) -> Option<&'static Chrome> {
    CHROMES.iter().find(|(n, _)| *n == id).map(|(_, c)| c)
}

/// Keyswitch colours for articulations without their own: fixed, so a skin's keyboard looks
/// the same in every theme.
pub const KEYSWITCH_COLOURS: [u32; 6] =
    [0xff7a59, 0xffd166, 0x06d6a0, 0x4cc9f0, 0xef476f, 0x9b5de5];

/// The keyboard's colours: the playable range and keyswitches from the playing guide, and
/// the active articulation (`active`, else the instrument's default, else the first).
pub fn key_info(p: &Project, inst: &HausInstrument, active: Option<ArticulationId>) -> KeyInfo {
    let guide = crate::views_m3::guide(p, inst);
    let mut keyswitches = Vec::new();
    for (i, a) in inst.articulations.iter().enumerate() {
        if let ArticulationTrigger::Key { key } = a.trigger {
            keyswitches.push((
                key,
                a.color
                    .unwrap_or(KEYSWITCH_COLOURS[i % KEYSWITCH_COLOURS.len()]),
            ));
        }
    }
    let active = active
        .filter(|a| inst.articulation(*a).is_some())
        .or(inst.settings.default_articulation)
        .or_else(|| inst.articulations.first().map(|a| a.id));
    let active = active.and_then(|a| match inst.articulation(a)?.trigger {
        ArticulationTrigger::Key { key } => Some(key),
        _ => None,
    });
    KeyInfo {
        range: guide.range,
        keyswitches,
        active,
    }
}

/// A control's value as plain text (a label bound to a control shows it).
pub fn value_text(c: &ph_core::Control, v: f32) -> String {
    match c.kind {
        ControlKind::Menu => c
            .display
            .labels
            .get(v.round().max(0.0) as usize)
            .cloned()
            .unwrap_or_default(),
        ControlKind::Switch | ControlKind::Button => if v > (c.min + c.max) * 0.5 {
            "on"
        } else {
            "off"
        }
        .into(),
        _ => format!("{v:.2}"),
    }
}

/// What widget `w` shows when its control has value `value` (the saved value when `None`).
pub fn widget_state(inst: &HausInstrument, w: &SkinWidget, value: Option<f32>) -> WidgetState {
    let Some(c) = w.control.as_deref().and_then(|n| inst.control_named(n)) else {
        return WidgetState::default();
    };
    let v = value.unwrap_or(c.value).clamp(c.min, c.max);
    let norm = if c.max > c.min {
        (v - c.min) / (c.max - c.min)
    } else {
        0.0
    };
    WidgetState {
        norm,
        value: v - c.min,
        items: c.display.labels.clone(),
        value_text: value_text(c, v),
        hover: false,
        pressed: false,
        bound: true,
    }
}

/// The files the skin's images are read from: `<project>/<ui_reference>` (absolute ones
/// as they are).
pub fn image_path(project_dir: &Path, inst: &HausInstrument, file: &str) -> PathBuf {
    let r = inst.ui_reference(file);
    let p = Path::new(&r);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        project_dir.join(p)
    }
}

/// The skin's image files, decoded once, and what could not be read (missing, too large,
/// not PNG). The total is capped at [`MAX_SKIN_BYTES`]: files past it are not read.
pub fn load_images(
    project_dir: &Path,
    inst: &HausInstrument,
) -> (BTreeMap<String, Image>, Vec<String>) {
    let mut out = BTreeMap::new();
    let mut warnings = Vec::new();
    let Some(skin) = &inst.skin else {
        return (out, warnings);
    };
    let mut total = 0u64;
    for f in skin.files() {
        let path = image_path(project_dir, inst, &f);
        let size = std::fs::metadata(&path).map(|m| m.len());
        let read = match size {
            Err(_) => Err("missing".to_string()),
            Ok(n) if total + n > MAX_SKIN_BYTES => Err("past the skin's 64 MiB total".into()),
            Ok(n) => {
                total += n;
                std::fs::read(&path)
                    .map_err(|e| e.to_string())
                    .and_then(|b| decode_png(&b))
            }
        };
        match read {
            Ok(img) => {
                out.insert(f, img);
            }
            Err(e) => warnings.push(format!("image {f}: {e}; the app's own widget is drawn")),
        }
    }
    (out, warnings)
}

/// The skin of `inst` as a picture `width` pixels wide (the height follows the panel),
/// framed in theme `theme`'s chrome, with every control at its saved value. Returns the
/// PNG and the warnings (the model's and the images').
pub fn skin_png(
    p: &Project,
    inst: &HausInstrument,
    project_dir: &Path,
    theme: &str,
    width: u32,
) -> Result<(Vec<u8>, Vec<String>), String> {
    let Some(skin) = &inst.skin else {
        return Err(format!(
            "{} has no skin: its window shows the generic panel (sampler.skin_set writes one)",
            inst.name
        ));
    };
    let chrome = chrome(theme)
        .ok_or_else(|| format!("unknown theme {theme:?}: neon-red, neon-slate or red-line"))?;
    let (images, mut warnings) = load_images(project_dir, inst);
    let mut w = ph_core::skin_warnings(inst);
    w.append(&mut warnings);
    let img = picture(p, inst, skin, &images, chrome, width, None);
    Ok((img.png(), w))
}

/// The picture itself, for the snapshot and the UI's reference images: `values` overrides
/// each widget's control value (the UI passes automated values).
pub fn picture(
    p: &Project,
    inst: &HausInstrument,
    skin: &Skin,
    images: &BTreeMap<String, Image>,
    chrome: &Chrome,
    width: u32,
    active: Option<ArticulationId>,
) -> Image {
    let states: Vec<WidgetState> = skin
        .widgets
        .iter()
        .map(|w| widget_state(inst, w, None))
        .collect();
    let sizes = |k: &ImageKey| match k {
        ImageKey::File(f) => images.get(f).map(|i| (i.width, i.height)),
        ImageKey::Builtin(b) => {
            let (n, w, h) = b.shape();
            Some((w, h * n))
        }
    };
    let keys = key_info(p, inst, active);
    let ops = scene(skin, &states, &sizes, &keys);
    let height = picture_height(skin, width);
    render(
        skin,
        &ops,
        &|k| match k {
            ImageKey::File(f) => images.get(f).cloned(),
            ImageKey::Builtin(_) => None,
        },
        width,
        height,
        chrome,
        &inst.name,
    )
}

/// The height of a picture `width` wide: the title bar plus the panel at that width.
pub fn picture_height(skin: &Skin, width: u32) -> u32 {
    let panel = ((width as f32 - 2.0) * skin.height / skin.width).round() as u32;
    (panel + ph_analysis::skin::TITLE_H + 2).clamp(64, 8192)
}

/// Where each control appears on the skin, for `get_state { view: controls }`: per control
/// name, the widgets showing it (`widget` index, `kind`, `rect` [x, y, width, height] in skin
/// pixels).
pub fn placements(inst: &HausInstrument) -> BTreeMap<String, Vec<Value>> {
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if let Some(s) = &inst.skin {
        for (n, w) in s.widgets.iter().enumerate() {
            if let Some(c) = &w.control
                && !matches!(w.kind, WidgetKind::Other(_))
            {
                out.entry(c.clone()).or_default().push(json!({
                    "widget": n, "kind": w.kind.name(), "rect": [w.x, w.y, w.width, w.height],
                }));
            }
        }
    }
    out
}

/// The instrument-level `skin` entry of the controls view: size, widget count, image
/// files, warnings; `null` without a skin.
pub fn summary(inst: &HausInstrument, project_dir: &Path) -> Value {
    let Some(s) = &inst.skin else {
        let w = ph_core::skin_warnings(inst);
        return if w.is_empty() {
            Value::Null
        } else {
            json!({ "warnings": w })
        };
    };
    let mut warnings = ph_core::skin_warnings(inst);
    for f in s.files() {
        if !image_path(project_dir, inst, &f).is_file() {
            warnings.push(format!(
                "image {f} is missing; the app's own widget is drawn"
            ));
        }
    }
    json!({
        "width": s.width, "height": s.height, "widgets": s.widgets.len(),
        "files": inst.ui, "warnings": warnings,
    })
}
