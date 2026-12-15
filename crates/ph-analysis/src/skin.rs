//! Instrument skins (M3b/T4): the layout maths both renderers share, and a deterministic
//! CPU renderer for snapshots and reference images.
//!
//! [`scene`] turns a [`Skin`] plus what each widget shows now ([`WidgetState`]) into a list
//! of drawing operations ([`Op`]) in skin pixels. The app's instrument window paints that list
//! with egui (and draws its own widgets where an [`Op::Fallback`] says so); [`render`]
//! rasterises the same list here with integer arithmetic only (bilinear image filtering in
//! fixed point, the built-in bitmap font), so a picture is the same bytes on every platform.
//! Nothing here touches the audio thread; images are decoded once ([`decode_png`]) and kept
//! by the caller.

use crate::text::{self, GLYPH_H, GLYPH_W};
use ph_core::{
    BuiltinImage, KeyColor, MAX_SKIN_IMAGE_BYTES, MAX_SKIN_IMAGE_PIXELS, Skin, SkinColor,
    SkinImage, SkinWidget, StripOrientation, TextAlign, WidgetKind,
};
use std::collections::BTreeMap;

/// A decoded image: `width × height` premultiplied RGBA pixels, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Image {
    fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            rgba: vec![0; width as usize * height as usize * 4],
        }
    }

    /// Straight (not premultiplied) RGBA, for encoders and egui.
    pub fn straight(&self) -> Vec<u8> {
        let mut out = self.rgba.clone();
        for p in out.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            if a != 0 && a != 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
                }
            }
        }
        out
    }

    /// The image as a PNG file.
    pub fn png(&self) -> Vec<u8> {
        let mut pm = tiny_skia::Pixmap::new(self.width, self.height).expect("image size");
        pm.data_mut().copy_from_slice(&self.rgba);
        pm.encode_png().expect("encode png")
    }
}

/// Decodes a PNG file into premultiplied RGBA, refusing files over
/// [`MAX_SKIN_IMAGE_BYTES`] or [`MAX_SKIN_IMAGE_PIXELS`] (checked from the header before
/// decoding). Other formats are refused with a reason.
pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    if bytes.len() as u64 > MAX_SKIN_IMAGE_BYTES {
        return Err("larger than 16 MiB".into());
    }
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        if bytes.starts_with(&[0xff, 0xd8]) {
            return Err("a JPEG image: only PNG is drawn".into());
        }
        return Err("not a PNG image".into());
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    if w == 0 || h == 0 || w as u64 * h as u64 > MAX_SKIN_IMAGE_PIXELS || w > 8192 || h > 8192 {
        return Err(format!("{w} x {h} pixels: at most 4096 x 4096"));
    }
    let pm = tiny_skia::Pixmap::decode_png(bytes).map_err(|e| format!("bad PNG: {e}"))?;
    Ok(Image {
        width: pm.width(),
        height: pm.height(),
        rgba: pm.data().to_vec(),
    })
}

// ---- deterministic maths (no libm) ------------------------------------------------------

const PI: f32 = std::f32::consts::PI;

/// sin and cos by a fixed polynomial after range reduction: the same bits everywhere.
fn sin_cos(a: f32) -> (f32, f32) {
    let tau = 2.0 * PI;
    let mut x = a - tau * (a / tau).floor();
    if x > PI {
        x -= tau;
    }
    // fold into -π/2..=π/2, where the series is accurate
    let mut flip = 1.0;
    if x > PI / 2.0 {
        x = PI - x;
        flip = -1.0;
    } else if x < -PI / 2.0 {
        x = -PI - x;
        flip = -1.0;
    }
    let s = |x: f32| {
        let x2 = x * x;
        x * (1.0
            - x2 / 6.0
                * (1.0 - x2 / 20.0 * (1.0 - x2 / 42.0 * (1.0 - x2 / 72.0 * (1.0 - x2 / 110.0)))))
    };
    let c = |x: f32| {
        let x2 = x * x;
        1.0 - x2 / 2.0
            * (1.0
                - x2 / 12.0
                    * (1.0
                        - x2 / 30.0 * (1.0 - x2 / 56.0 * (1.0 - x2 / 90.0 * (1.0 - x2 / 132.0)))))
    };
    (s(x), flip * c(x))
}

/// The angle of `(x, y)` in `-π..=π`, by a fixed polynomial.
fn atan2(y: f32, x: f32) -> f32 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let (ax, ay) = (x.abs(), y.abs());
    let (t, swap) = if ay > ax {
        (ax / ay, true)
    } else {
        (ay / ax, false)
    };
    let t2 = t * t;
    let mut r = t
        * (0.999_866
            + t2 * (-0.330_299_5 + t2 * (0.180_141 + t2 * (-0.085_133 + t2 * 0.020_835_1))));
    if swap {
        r = PI / 2.0 - r;
    }
    if x < 0.0 {
        r = PI - r;
    }
    if y < 0.0 { -r } else { r }
}

// ---- built-in images ---------------------------------------------------------------------

fn put(img: &mut Image, x: u32, y: u32, c: [u8; 4]) {
    let i = (y as usize * img.width as usize + x as usize) * 4;
    let a = c[3] as u32;
    let pre = |v: u8| ((v as u32 * a + 127) / 255) as u8;
    img.rgba[i..i + 4].copy_from_slice(&[pre(c[0]), pre(c[1]), pre(c[2]), c[3]]);
}

/// The knob's travel: from 225° (bottom left) clockwise 270° to -45°, as the app's knob.
const KNOB_FROM: f32 = 0.75 * PI;
const KNOB_SPAN: f32 = 1.5 * PI;

/// A built-in image (strip), generated the same everywhere.
pub fn builtin(b: BuiltinImage) -> Image {
    let (frames, fw, fh) = b.shape();
    let (w, h) = (fw, fh * frames);
    let mut img = Image::new(w, h);
    let track = [0x2b, 0x3a, 0x4a, 255];
    let cap = [0x1e, 0x2a, 0x36, 255];
    let lit = [0x38, 0xc6, 0xff, 255];
    let ink = [0xdb, 0xe7, 0xf3, 255];
    match b {
        BuiltinImage::Knob => {
            for f in 0..frames {
                let t = f as f32 / (frames - 1) as f32;
                let cur = KNOB_FROM + KNOB_SPAN * t;
                let (ps, pc) = sin_cos(cur);
                for y in 0..fh {
                    for x in 0..fw {
                        let dx = x as f32 + 0.5 - fw as f32 / 2.0;
                        let dy = y as f32 + 0.5 - fh as f32 / 2.0;
                        let r = (dx * dx + dy * dy).sqrt() / (fw as f32 / 2.0);
                        // the angle along the travel, 0 at the start
                        let mut a = atan2(dy, dx) - KNOB_FROM;
                        while a < 0.0 {
                            a += 2.0 * PI;
                        }
                        let along = a <= KNOB_SPAN;
                        let c = if (0.78..0.96).contains(&r) && along {
                            if a <= KNOB_SPAN * t { lit } else { track }
                        } else if r < 0.68 {
                            // the pointer: near the line from the centre at `cur`
                            let proj = dx * pc + dy * ps;
                            let off = (dx * ps - dy * pc).abs();
                            if proj > fw as f32 * 0.08 && off < fw as f32 * 0.035 {
                                ink
                            } else {
                                cap
                            }
                        } else {
                            continue;
                        };
                        put(&mut img, x, f * fh + y, c);
                    }
                }
            }
        }
        BuiltinImage::Slider => {
            for f in 0..frames {
                let t = f as f32 / (frames - 1) as f32;
                let cap_h = fh / 8;
                let travel = fh - cap_h;
                let cap_y = travel - (travel as f32 * t).round() as u32;
                for y in 0..fh {
                    for x in 0..fw {
                        let mid = x >= fw / 2 - 2 && x < fw / 2 + 2;
                        let c = if y >= cap_y && y < cap_y + cap_h && x > 2 && x < fw - 3 {
                            if y == cap_y + cap_h / 2 { ink } else { cap }
                        } else if mid && y > cap_y {
                            lit
                        } else if mid {
                            track
                        } else {
                            continue;
                        };
                        put(&mut img, x, f * fh + y, c);
                    }
                }
            }
        }
        BuiltinImage::Button => {
            for f in 0..frames {
                let on = f == 1;
                for y in 0..fh {
                    for x in 0..fw {
                        let edge = x < 2 || y < 2 || x >= fw - 2 || y >= fh - 2;
                        let c = match (edge, on) {
                            (true, true) => lit,
                            (true, false) => track,
                            (false, true) => [0x0e, 0x4a, 0x63, 255],
                            (false, false) => cap,
                        };
                        put(&mut img, x, f * fh + y, c);
                    }
                }
            }
        }
        BuiltinImage::Background => {
            for y in 0..h {
                let k = (y * 24 / h) as u8;
                for x in 0..w {
                    put(&mut img, x, y, [0x0b + k / 2, 0x10 + k / 2, 0x16 + k, 255]);
                }
            }
        }
    }
    img
}

// ---- the layout ---------------------------------------------------------------------------

/// Which image an operation draws.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImageKey {
    /// A file under `ui/`, by its path.
    File(String),
    Builtin(BuiltinImage),
}

impl ImageKey {
    /// The key of an image reference: its file, else its built-in.
    pub fn of(i: &SkinImage) -> Option<ImageKey> {
        match (&i.file, i.builtin) {
            (Some(f), _) => Some(ImageKey::File(f.clone())),
            (None, Some(b)) => Some(ImageKey::Builtin(b)),
            _ => None,
        }
    }
}

/// A rectangle `[x, y, width, height]`.
pub type Rect = [f32; 4];

/// What a widget shows now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WidgetState {
    /// The control's value normalised over its range (0..=1).
    pub norm: f32,
    /// The control's value (a menu's item index, a switch's 0 or 1).
    pub value: f32,
    /// Items of a menu control, so the current one can be shown.
    pub items: Vec<String>,
    /// The value as text (a label bound to a control shows it).
    pub value_text: String,
    pub hover: bool,
    pub pressed: bool,
    /// The widget's control was found (else the widget is not drawn).
    pub bound: bool,
}

/// What a keyboard colours, from the instrument's playing guide.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyInfo {
    /// The playable range, inclusive.
    pub range: Option<[u8; 2]>,
    /// Keyswitch keys with their articulation colour (`0xRRGGBB`).
    pub keyswitches: Vec<(u8, u32)>,
    /// The key of the active articulation.
    pub active: Option<u8>,
}

/// One drawing operation, in skin pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Fill {
        rect: Rect,
        color: SkinColor,
    },
    /// Part `src` (`[x, y, w, h]` in image pixels) of an image, stretched over `dst`.
    Image {
        key: ImageKey,
        src: [u32; 4],
        dst: Rect,
    },
    Text {
        rect: Rect,
        text: String,
        size: f32,
        color: SkinColor,
        align: TextAlign,
    },
    /// A rectangle outline `width` pixels wide, inside `rect`.
    Frame {
        rect: Rect,
        color: SkinColor,
        width: f32,
    },
    /// Widget `widget` has no usable image: the app draws its own widget of this kind here.
    Fallback {
        widget: usize,
        kind: WidgetKind,
        rect: Rect,
        norm: f32,
    },
}

/// The frame of a strip a normalised value picks: `round(norm × (frames − 1))`.
pub fn frame_for(norm: f32, frames: u32) -> u32 {
    let n = frames.max(1);
    let f = (norm.clamp(0.0, 1.0) * (n - 1) as f32).round() as u32;
    f.min(n - 1)
}

/// Where frame `index` of an `frames`-frame strip lies in an image of `w × h`.
pub fn frame_rect(w: u32, h: u32, frames: u32, o: StripOrientation, index: u32) -> [u32; 4] {
    let n = frames.max(1);
    let i = index.min(n - 1);
    match o {
        StripOrientation::Vertical => {
            let fh = (h / n).max(1);
            [0, (i * fh).min(h.saturating_sub(1)), w, fh.min(h)]
        }
        StripOrientation::Horizontal => {
            let fw = (w / n).max(1);
            [(i * fw).min(w.saturating_sub(1)), 0, fw.min(w), h]
        }
    }
}

/// How the skin fits a `w × h` area keeping its aspect ratio: scale and the offset of its
/// top-left corner (centred).
pub fn fit(skin: &Skin, w: f32, h: f32) -> (f32, f32, f32) {
    let s = (w / skin.width).min(h / skin.height).max(0.0);
    let (sw, sh) = (skin.width * s, skin.height * s);
    (s, ((w - sw) / 2.0).floor(), ((h - sh) / 2.0).floor())
}

fn rect_of(w: &SkinWidget) -> Rect {
    [w.x, w.y, w.width, w.height]
}

/// The size of an image the scene may draw, `None` when it is missing or unreadable.
pub type Sizes<'a> = &'a dyn Fn(&ImageKey) -> Option<(u32, u32)>;

fn image_op(i: &SkinImage, index: u32, dst: Rect, sizes: Sizes) -> Option<Op> {
    let key = ImageKey::of(i)?;
    let (w, h) = sizes(&key)?;
    let frames = i.frame_count();
    Some(Op::Image {
        src: frame_rect(w, h, frames, i.orientation, index),
        key,
        dst,
    })
}

/// The white keys between `lo` and `hi` and where each key lies in `r` (`black` keys narrower,
/// over the joins).
fn key_rects(lo: u8, hi: u8, r: Rect) -> Vec<(u8, bool, Rect)> {
    let black = |k: u8| matches!(k % 12, 1 | 3 | 6 | 8 | 10);
    let whites: Vec<u8> = (lo..=hi).filter(|k| !black(*k)).collect();
    let n = whites.len().max(1) as f32;
    let ww = r[2] / n;
    let mut out = Vec::new();
    for (i, k) in whites.iter().enumerate() {
        out.push((*k, false, [r[0] + ww * i as f32, r[1], ww, r[3]]));
    }
    for k in lo..=hi {
        if black(k) {
            // between the white keys k-1 and k+1
            let left = whites.iter().position(|w| *w == k - 1);
            if let Some(i) = left {
                let x = r[0] + ww * (i as f32 + 1.0) - ww * 0.3;
                out.push((k, true, [x, r[1], ww * 0.6, r[3] * 0.62]));
            }
        }
    }
    out
}

fn keyboard_ops(w: &SkinWidget, keys: &KeyInfo, out: &mut Vec<Op>) {
    let r = rect_of(w);
    let [lo, hi] = w.keys.unwrap_or_else(|| {
        let mut lo = keys.range.map_or(36, |r| r[0]);
        let mut hi = keys.range.map_or(96, |r| r[1]);
        for (k, _) in &keys.keyswitches {
            lo = lo.min(*k);
            hi = hi.max(*k);
        }
        // whole octaves, C to B
        let lo = lo - lo % 12;
        let hi = (hi + (11 - hi % 12)).min(127);
        [lo, hi]
    });
    let ks: BTreeMap<u8, u32> = keys.keyswitches.iter().copied().collect();
    let in_range = |k: u8| keys.range.is_some_and(|[a, b]| (a..=b).contains(&k));
    let colour_of = |k: u8, c: &[KeyColor]| {
        c.iter()
            .rev()
            .find(|c| (c.lo..=c.hi).contains(&k))
            .map(|c| c.color)
    };
    let range_col = w.range_color.unwrap_or(SkinColor::rgb(0x3ddc97));
    let active_col = w.active_color.unwrap_or(SkinColor::rgb(0xffcc33));
    let mark_h = (r[3] * 0.08).max(2.0);
    let body = [r[0], r[1] + mark_h, r[2], r[3] - mark_h];
    out.push(Op::Fill {
        rect: r,
        color: SkinColor::rgb(0x101010),
    });
    for (k, black, kr) in key_rects(lo, hi, body) {
        let base = if black {
            SkinColor::rgb(0x18181c)
        } else {
            SkinColor::rgb(0xf2f2ee)
        };
        let inset = [kr[0] + 0.5, kr[1], (kr[2] - 1.0).max(0.0), kr[3]];
        out.push(Op::Fill {
            rect: inset,
            color: base,
        });
        if let Some(c) = colour_of(k, &w.colors) {
            out.push(Op::Fill {
                rect: inset,
                color: c,
            });
        }
        if let Some(c) = ks.get(&k) {
            let c = w.keyswitch_color.unwrap_or(SkinColor::rgb(*c));
            out.push(Op::Fill {
                rect: inset,
                color: c,
            });
            if keys.active == Some(k) {
                out.push(Op::Frame {
                    rect: inset,
                    color: active_col,
                    width: (kr[2] * 0.18).clamp(1.0, 3.0),
                });
            }
        }
        if !black && in_range(k) {
            out.push(Op::Fill {
                rect: [kr[0] + 0.5, r[1], (kr[2] - 1.0).max(0.0), mark_h - 1.0],
                color: range_col,
            });
        }
    }
}

/// The drawing operations of the whole panel, in skin pixels, back to front. `states[i]`
/// is what widget `i` shows (missing entries draw as unbound). A widget whose control was
/// not found, or of an unknown kind, draws nothing.
pub fn scene(skin: &Skin, states: &[WidgetState], sizes: Sizes, keys: &KeyInfo) -> Vec<Op> {
    let mut out = vec![Op::Fill {
        rect: [0.0, 0.0, skin.width, skin.height],
        color: skin.background_color.unwrap_or(SkinColor::rgb(0)),
    }];
    if let Some(b) = &skin.background
        && let Some(op) = image_op(b, 0, [0.0, 0.0, skin.width, skin.height], sizes)
    {
        out.push(op);
    }
    let none = WidgetState::default();
    for (n, w) in skin.widgets.iter().enumerate() {
        let st = states.get(n).unwrap_or(&none);
        widget_ops(n, w, st, sizes, keys, &mut out);
    }
    out
}

fn text_op(w: &SkinWidget, text: String, color: SkinColor, out: &mut Vec<Op>) {
    if text.is_empty() {
        return;
    }
    out.push(Op::Text {
        rect: rect_of(w),
        text,
        size: w.text_size.unwrap_or(12.0),
        color: w.text_color.unwrap_or(color),
        align: w.align.unwrap_or_default(),
    });
}

fn widget_ops(
    n: usize,
    w: &SkinWidget,
    st: &WidgetState,
    sizes: Sizes,
    keys: &KeyInfo,
    out: &mut Vec<Op>,
) {
    let r = rect_of(w);
    let needs_control = w.kind.drives_control();
    if (needs_control || w.control.is_some()) && !st.bound {
        return;
    }
    if let Some(c) = w.background_color {
        out.push(Op::Fill { rect: r, color: c });
    }
    // which picture: pressed, then hover, then the normal one
    let pick = || {
        if st.pressed && w.pressed.is_some() {
            w.pressed.as_ref()
        } else if st.hover && w.hover.is_some() {
            w.hover.as_ref()
        } else {
            w.image.as_ref()
        }
    };
    let white = SkinColor::rgb(0xffffff);
    match &w.kind {
        WidgetKind::Knob | WidgetKind::Slider => {
            let op =
                pick().and_then(|i| image_op(i, frame_for(st.norm, i.frame_count()), r, sizes));
            out.push(op.unwrap_or(Op::Fallback {
                widget: n,
                kind: w.kind.clone(),
                rect: r,
                norm: st.norm,
            }));
        }
        WidgetKind::Button | WidgetKind::Switch | WidgetKind::Menu => {
            let idx = st.value.round().max(0.0) as usize;
            let op = if !w.states.is_empty() {
                let s = &w.states[idx.min(w.states.len() - 1)];
                // hover/pressed images replace a state image only for the first state
                let over = if st.pressed && w.pressed.is_some() {
                    w.pressed.as_ref()
                } else if st.hover {
                    w.hover.as_ref()
                } else {
                    None
                };
                let i = if idx == 0 { over.unwrap_or(s) } else { s };
                image_op(i, 0, r, sizes)
            } else {
                pick().and_then(|i| {
                    let frames = i.frame_count();
                    let f = if w.kind == WidgetKind::Menu {
                        idx as u32
                    } else if st.norm > 0.5 {
                        frames - 1
                    } else {
                        0
                    };
                    image_op(i, f, r, sizes)
                })
            };
            let drew = op.is_some();
            match op {
                Some(op) => out.push(op),
                None if w.kind != WidgetKind::Menu || w.background_color.is_none() => {
                    out.push(Op::Fallback {
                        widget: n,
                        kind: w.kind.clone(),
                        rect: r,
                        norm: st.norm,
                    })
                }
                None => {}
            }
            let text = match &w.kind {
                WidgetKind::Menu => st.items.get(idx).cloned().unwrap_or_default(),
                _ => w.text.clone().unwrap_or_default(),
            };
            if drew || w.kind == WidgetKind::Menu {
                text_op(w, text, white, out);
            }
        }
        WidgetKind::Label => {
            if let Some(op) = w.image.as_ref().and_then(|i| image_op(i, 0, r, sizes)) {
                out.push(op);
            }
            let text = match (&w.control, &w.text) {
                (Some(_), _) => st.value_text.clone(),
                (None, Some(t)) => t.clone(),
                _ => String::new(),
            };
            text_op(w, text, white, out);
        }
        WidgetKind::Image => {
            if let Some(op) = w
                .image
                .as_ref()
                .and_then(|i| image_op(i, frame_for(st.norm, i.frame_count()), r, sizes))
            {
                out.push(op);
            }
        }
        WidgetKind::Keyboard => keyboard_ops(w, keys, out),
        WidgetKind::Other(_) => {}
    }
}

// ---- the CPU renderer -----------------------------------------------------------------------

/// The window chrome around a rendered panel: the theme's colours (`0xRRGGBB`). The skin
/// itself never follows the theme; the chrome does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chrome {
    /// Letterbox around the panel.
    pub well: u32,
    /// The title bar.
    pub bar: u32,
    pub text: u32,
    /// The border.
    pub accent: u32,
}

/// Title bar height of a rendered picture, pixels.
pub const TITLE_H: u32 = 24;

struct Canvas {
    w: i64,
    h: i64,
    px: Vec<u8>,
}

impl Canvas {
    fn blend(&mut self, x: i64, y: i64, s: [u32; 4]) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return;
        }
        let i = ((y * self.w + x) * 4) as usize;
        let inv = 255 - s[3];
        for c in 0..4 {
            let d = self.px[i + c] as u32;
            self.px[i + c] = (s[c] + (d * inv + 127) / 255).min(255) as u8;
        }
    }

    /// Fills pixels whose centres lie in `[x0, x1) × [y0, y1)` (device pixels).
    fn fill(&mut self, r: [f32; 4], c: SkinColor) {
        let [cr, cg, cb, a] = c.rgba();
        let a = a as u32;
        let pre = |v: u8| (v as u32 * a + 127) / 255;
        let s = [pre(cr), pre(cg), pre(cb), a];
        let (x0, y0) = ((r[0] - 0.5).ceil() as i64, (r[1] - 0.5).ceil() as i64);
        let (x1, y1) = (
            (r[0] + r[2] - 0.5).ceil() as i64,
            (r[1] + r[3] - 0.5).ceil() as i64,
        );
        for y in y0.max(0)..y1.min(self.h) {
            for x in x0.max(0)..x1.min(self.w) {
                self.blend(x, y, s);
            }
        }
    }

    /// Bilinear sampling in 16.16 fixed point, at pixel centres.
    fn image(&mut self, img: &Image, src: [u32; 4], dst: [f32; 4]) {
        let (x0, y0) = ((dst[0] - 0.5).ceil() as i64, (dst[1] - 0.5).ceil() as i64);
        let (x1, y1) = (
            (dst[0] + dst[2] - 0.5).ceil() as i64,
            (dst[1] + dst[3] - 0.5).ceil() as i64,
        );
        if dst[2] <= 0.0 || dst[3] <= 0.0 || src[2] == 0 || src[3] == 0 {
            return;
        }
        // source position (16.16) of a destination pixel centre
        let sx = (src[2] as f32 / dst[2] * 65536.0) as i64;
        let sy = (src[3] as f32 / dst[3] * 65536.0) as i64;
        let ox = ((x0 as f32 + 0.5 - dst[0]) * src[2] as f32 / dst[2] * 65536.0) as i64 - 32768;
        let oy = ((y0 as f32 + 0.5 - dst[1]) * src[3] as f32 / dst[3] * 65536.0) as i64 - 32768;
        let (sw, sh) = (src[2] as i64, src[3] as i64);
        let at = |x: i64, y: i64| -> [u32; 4] {
            let x = (src[0] as i64 + x.clamp(0, sw - 1)) as usize;
            let y = (src[1] as i64 + y.clamp(0, sh - 1)) as usize;
            let i = (y * img.width as usize + x) * 4;
            let p = &img.rgba[i..i + 4];
            [p[0] as u32, p[1] as u32, p[2] as u32, p[3] as u32]
        };
        for (j, y) in (y0..y1).enumerate() {
            if y < 0 || y >= self.h {
                continue;
            }
            let fy = oy + sy * j as i64;
            let (iy, wy) = (fy >> 16, (fy & 0xffff) as u32 >> 8);
            for (i, x) in (x0..x1).enumerate() {
                if x < 0 || x >= self.w {
                    continue;
                }
                let fx = ox + sx * i as i64;
                let (ix, wx) = (fx >> 16, (fx & 0xffff) as u32 >> 8);
                let (a, b, c, d) = (
                    at(ix, iy),
                    at(ix + 1, iy),
                    at(ix, iy + 1),
                    at(ix + 1, iy + 1),
                );
                let mut s = [0u32; 4];
                for k in 0..4 {
                    let top = a[k] * (256 - wx) + b[k] * wx;
                    let bot = c[k] * (256 - wx) + d[k] * wx;
                    s[k] = (top * (256 - wy) + bot * wy + 32768) >> 16;
                }
                self.blend(x, y, s);
            }
        }
    }

    fn text(&mut self, r: [f32; 4], t: &str, size: f32, c: SkinColor, align: TextAlign) {
        let scale = ((size / 8.0).round() as u32).max(1);
        let tw = text::width(t, scale) as f32;
        let th = (GLYPH_H * scale) as f32;
        let x = match align {
            TextAlign::Left => r[0] + 2.0,
            TextAlign::Center => r[0] + (r[2] - tw) / 2.0,
            TextAlign::Right => r[0] + r[2] - tw - 2.0,
        }
        .round() as i64;
        let y = (r[1] + (r[3] - th) / 2.0).round() as i64;
        let mut cx = x;
        for ch in t.chars() {
            if let Some(rows) = text::glyph(ch) {
                for (ry, row) in rows.iter().enumerate() {
                    for (rx, b) in row.bytes().enumerate() {
                        if b == b'#' {
                            let px = cx + (rx as u32 * scale) as i64;
                            let py = y + (ry as u32 * scale) as i64;
                            self.fill([px as f32, py as f32, scale as f32, scale as f32], c);
                        }
                    }
                }
            }
            cx += ((GLYPH_W + 1) * scale) as i64;
        }
    }
}

/// Renders a scene to a `width × height` picture: the panel fitted into the area under a
/// title bar (with `title`), letterboxed and framed in the chrome's colours. Images come from
/// `images`; a [`Op::Fallback`] draws the built-in image of its kind (the app's own widget in
/// the window). Integer arithmetic only, so the same input gives the same pixels everywhere.
pub fn render(
    skin: &Skin,
    ops: &[Op],
    images: &dyn Fn(&ImageKey) -> Option<Image>,
    width: u32,
    height: u32,
    chrome: &Chrome,
    title: &str,
) -> Image {
    let mut cv = Canvas {
        w: width as i64,
        h: height as i64,
        px: vec![0; width as usize * height as usize * 4],
    };
    let full = [0.0, 0.0, width as f32, height as f32];
    cv.fill(full, SkinColor::rgb(chrome.well));
    cv.fill(
        [0.0, 0.0, width as f32, TITLE_H as f32],
        SkinColor::rgb(chrome.bar),
    );
    cv.text(
        [6.0, 0.0, width as f32 - 12.0, TITLE_H as f32],
        title,
        16.0,
        SkinColor::rgb(chrome.text),
        TextAlign::Left,
    );
    let area_h = height.saturating_sub(TITLE_H + 2) as f32;
    let (s, ox, oy) = fit(skin, width as f32 - 2.0, area_h);
    let (ox, oy) = (ox + 1.0, oy + TITLE_H as f32 + 1.0);
    let map = |r: Rect| -> Rect {
        let x0 = (ox + r[0] * s).round();
        let y0 = (oy + r[1] * s).round();
        let x1 = (ox + (r[0] + r[2]) * s).round();
        let y1 = (oy + (r[1] + r[3]) * s).round();
        [x0, y0, x1 - x0, y1 - y0]
    };
    let mut cache: BTreeMap<ImageKey, Option<Image>> = BTreeMap::new();
    let mut get = |k: &ImageKey| -> Option<Image> {
        cache
            .entry(k.clone())
            .or_insert_with(|| match k {
                ImageKey::Builtin(b) => Some(builtin(*b)),
                _ => images(k),
            })
            .clone()
    };
    // clip to the panel: nothing a widget draws spills onto the chrome
    let panel = map([0.0, 0.0, skin.width, skin.height]);
    let mut pv = Canvas {
        w: cv.w,
        h: cv.h,
        px: vec![0; cv.px.len()],
    };
    for op in ops {
        match op {
            Op::Fill { rect, color } => pv.fill(map(*rect), *color),
            Op::Frame { rect, color, width } => {
                let r = map(*rect);
                let t = (width * s).round().max(1.0);
                pv.fill([r[0], r[1], r[2], t], *color);
                pv.fill([r[0], r[1] + r[3] - t, r[2], t], *color);
                pv.fill([r[0], r[1] + t, t, r[3] - 2.0 * t], *color);
                pv.fill([r[0] + r[2] - t, r[1] + t, t, r[3] - 2.0 * t], *color);
            }
            Op::Image { key, src, dst } => {
                if let Some(img) = get(key) {
                    pv.image(&img, *src, map(*dst));
                }
            }
            Op::Text {
                rect,
                text,
                size,
                color,
                align,
            } => pv.text(map(*rect), text, size * s, *color, *align),
            Op::Fallback {
                kind, rect, norm, ..
            } => {
                let b = match kind {
                    WidgetKind::Knob => BuiltinImage::Knob,
                    WidgetKind::Slider => BuiltinImage::Slider,
                    _ => BuiltinImage::Button,
                };
                let img = builtin(b);
                let frames = b.shape().0;
                let f = match kind {
                    WidgetKind::Knob | WidgetKind::Slider => frame_for(*norm, frames),
                    _ if *norm > 0.5 => 1,
                    _ => 0,
                };
                let src = frame_rect(img.width, img.height, frames, StripOrientation::Vertical, f);
                pv.image(&img, src, map(*rect));
            }
        }
    }
    // composite the panel, clipped
    let (px0, py0) = (panel[0].max(0.0) as i64, panel[1].max(0.0) as i64);
    let (px1, py1) = (
        ((panel[0] + panel[2]) as i64).min(cv.w),
        ((panel[1] + panel[3]) as i64).min(cv.h),
    );
    for y in py0..py1 {
        for x in px0..px1 {
            let i = ((y * cv.w + x) * 4) as usize;
            let p = &pv.px[i..i + 4];
            cv.blend(x, y, [p[0] as u32, p[1] as u32, p[2] as u32, p[3] as u32]);
        }
    }
    // the border
    let b = [
        panel[0] - 1.0,
        panel[1] - 1.0,
        panel[2] + 2.0,
        panel[3] + 2.0,
    ];
    let a = SkinColor::rgb(chrome.accent);
    cv.fill([b[0], b[1], b[2], 1.0], a);
    cv.fill([b[0], b[1] + b[3] - 1.0, b[2], 1.0], a);
    cv.fill([b[0], b[1], 1.0, b[3]], a);
    cv.fill([b[0] + b[2] - 1.0, b[1], 1.0, b[3]], a);
    Image {
        width,
        height,
        rgba: cv.px,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_polynomials_are_close_to_libm() {
        for i in -40..=40 {
            let a = i as f32 * 0.2;
            let (s, c) = sin_cos(a);
            assert!(
                (s - a.sin()).abs() < 1e-4 && (c - a.cos()).abs() < 1e-4,
                "{a}"
            );
            let (y, x) = (a.sin() * 3.0, a.cos() * 3.0);
            assert!((atan2(y, x) - y.atan2(x)).abs() < 1e-3, "{a}");
        }
    }

    #[test]
    fn frames_follow_the_value_and_strips_split_evenly() {
        assert_eq!(frame_for(0.0, 64), 0);
        assert_eq!(frame_for(1.0, 64), 63);
        assert_eq!(frame_for(0.5, 3), 1);
        assert_eq!(frame_for(2.0, 1), 0);
        assert_eq!(
            frame_rect(64, 640, 10, StripOrientation::Vertical, 3),
            [0, 192, 64, 64]
        );
        assert_eq!(
            frame_rect(310, 10, 31, StripOrientation::Horizontal, 30),
            [300, 0, 10, 10]
        );
        let s = Skin::new(200.0, 100.0);
        assert_eq!(fit(&s, 400.0, 400.0), (2.0, 0.0, 100.0));
    }

    #[test]
    fn built_ins_are_their_documented_size_and_png_round_trips() {
        for b in BuiltinImage::ALL {
            let img = builtin(b);
            let (f, w, h) = b.shape();
            assert_eq!((img.width, img.height), (w, h * f));
            let back = decode_png(&img.png()).unwrap();
            assert_eq!(back, img, "{b:?}");
        }
        assert!(
            decode_png(b"\xff\xd8\xff\xe0")
                .unwrap_err()
                .contains("JPEG")
        );
        assert!(decode_png(b"nope").is_err());
    }
}
