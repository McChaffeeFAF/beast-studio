//! Instrument skins (M3b/T4): a declarative panel layout drawn from the instrument's own
//! images. See `docs/formats/haus-skin.md`.
//!
//! A [`Skin`] is part of the instrument's own patch value ([`HausInstrument::skin`]), so
//! writing one (`sampler.skin_set`) is one undoable patch. In an instrument folder it is the
//! file `ui/skin.toml` ([`SKIN_FILE`]), listed in the instrument's `ui` files like its
//! images; `ph_formats::instrument` reads and writes it.
//!
//! Widgets name their control by **name**, never by id (control ids change on every load).
//! What a skin cannot show (a missing image, an unknown control, an unknown widget kind) is a
//! warning ([`skin_warnings`]), never an error: the widget falls back to the app's own. Only
//! the hard rules ([`validate_skin`]: paths stay inside `ui/`, sizes and counts within
//! their caps) refuse a skin. Keys this build does not know are kept (`extra`), so a skin
//! from a later build survives a round trip through an older one.

use crate::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The layout file's path inside the instrument folder.
pub const SKIN_FILE: &str = "ui/skin.toml";
/// The layout file's `format` key.
pub const SKIN_FORMAT_NAME: &str = "beast-skin";
/// Current version of the layout file. A file of a later version still loads (unknown keys
/// kept, unknown widget kinds not drawn) with a warning.
pub const SKIN_FILE_VERSION: u32 = 1;
/// Most widgets in one skin.
pub const MAX_SKIN_WIDGETS: usize = 512;
/// Largest panel side, in skin pixels.
pub const MAX_SKIN_SIDE: f32 = 4096.0;
/// Most frames in one image strip.
pub const MAX_STRIP_FRAMES: u32 = 1024;
/// Most colour ranges on one keyboard.
pub const MAX_KEY_COLORS: usize = 128;
/// Largest image file a skin may use (bytes).
pub const MAX_SKIN_IMAGE_BYTES: u64 = 16 << 20;
/// Largest decoded image (pixels): 4096 × 4096.
pub const MAX_SKIN_IMAGE_PIXELS: u64 = 4096 * 4096;
/// Largest total of a skin's image files (bytes).
pub const MAX_SKIN_BYTES: u64 = 64 << 20;
/// Longest text on one widget (bytes).
pub const MAX_SKIN_TEXT: usize = 256;

/// Unknown keys of a skin table, kept as they were.
pub type SkinExtra = BTreeMap<String, serde_json::Value>;

/// A colour, `0xAARRGGBB`. Written `"#rrggbb"` when opaque, else `"#aarrggbb"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SkinColor(pub u32);

impl SkinColor {
    pub const fn rgb(rgb: u32) -> Self {
        Self(0xff00_0000 | (rgb & 0x00ff_ffff))
    }
    pub fn alpha(self) -> u8 {
        (self.0 >> 24) as u8
    }
    /// `[r, g, b, a]`.
    pub fn rgba(self) -> [u8; 4] {
        [
            (self.0 >> 16) as u8,
            (self.0 >> 8) as u8,
            self.0 as u8,
            (self.0 >> 24) as u8,
        ]
    }
    /// Parses `#rrggbb`, `#aarrggbb` (the `#` optional).
    pub fn parse(s: &str) -> Option<Self> {
        let h = s.trim().trim_start_matches('#');
        if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(h, 16).ok()?;
        match h.len() {
            6 => Some(Self::rgb(v)),
            8 => Some(Self(v)),
            _ => None,
        }
    }
}

impl std::fmt::Display for SkinColor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.alpha() == 0xff {
            write!(f, "#{:06x}", self.0 & 0x00ff_ffff)
        } else {
            write!(f, "#{:08x}", self.0)
        }
    }
}

impl Serialize for SkinColor {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

impl<'de> Deserialize<'de> for SkinColor {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        SkinColor::parse(&s).ok_or_else(|| {
            serde::de::Error::custom(format!("colour {s:?}: write #rrggbb or #aarrggbb"))
        })
    }
}

impl JsonSchema for SkinColor {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "SkinColor".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^#?([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$",
            "description": "a colour, #rrggbb or #aarrggbb"
        })
    }
}

/// How a strip's frames are laid out in its image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StripOrientation {
    /// Frames stacked top to bottom (frame 0 at the top).
    #[default]
    Vertical,
    /// Frames side by side, left to right (frame 0 at the left).
    Horizontal,
}

impl StripOrientation {
    fn is_vertical(&self) -> bool {
        *self == StripOrientation::Vertical
    }
}

/// An image the app generates itself, for skins written without image files (agents).
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum BuiltinImage {
    /// A plain knob strip, 64 frames, vertical, 64 × 64 pixels a frame.
    Knob,
    /// A vertical slider strip, 64 frames, vertical, 32 × 128 a frame.
    Slider,
    /// A two-frame button or switch (off, on), vertical, 64 × 32 a frame.
    Button,
    /// A plain dark gradient background, 256 × 256.
    Background,
}

impl BuiltinImage {
    pub const ALL: [BuiltinImage; 4] = [
        BuiltinImage::Knob,
        BuiltinImage::Slider,
        BuiltinImage::Button,
        BuiltinImage::Background,
    ];
    /// Frames, frame width and frame height of the generated strip.
    pub fn shape(self) -> (u32, u32, u32) {
        match self {
            BuiltinImage::Knob => (64, 64, 64),
            BuiltinImage::Slider => (64, 32, 128),
            BuiltinImage::Button => (2, 64, 32),
            BuiltinImage::Background => (1, 256, 256),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            BuiltinImage::Knob => "knob",
            BuiltinImage::Slider => "slider",
            BuiltinImage::Button => "button",
            BuiltinImage::Background => "background",
        }
    }
}

fn one() -> u32 {
    1
}
fn is_one(v: &u32) -> bool {
    *v == 1
}

/// An image or image strip (filmstrip) a widget draws: a file under `ui/`, or a built-in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SkinImage {
    /// The image file, relative to the instrument folder, under `ui/` (`ui/knob.png`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// A generated image instead of a file (ignored when `file` is set).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub builtin: Option<BuiltinImage>,
    /// Frames in the strip (1 = a still image). A built-in's own count when absent.
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub frames: u32,
    /// How the frames are laid out.
    #[serde(default, skip_serializing_if = "StripOrientation::is_vertical")]
    pub orientation: StripOrientation,
    #[serde(flatten)]
    #[schemars(skip)]
    pub extra: SkinExtra,
}

impl SkinImage {
    /// A still image file.
    pub fn file(path: &str) -> Self {
        Self {
            file: Some(path.into()),
            builtin: None,
            frames: 1,
            orientation: StripOrientation::Vertical,
            extra: SkinExtra::new(),
        }
    }
    /// An image strip file.
    pub fn strip(path: &str, frames: u32, orientation: StripOrientation) -> Self {
        Self {
            frames,
            orientation,
            ..Self::file(path)
        }
    }
    /// A built-in image with its own frame count.
    pub fn builtin(b: BuiltinImage) -> Self {
        Self {
            file: None,
            builtin: Some(b),
            frames: b.shape().0,
            orientation: StripOrientation::Vertical,
            extra: SkinExtra::new(),
        }
    }
    /// The frames the strip has: its own count, or a built-in's when it names no file and
    /// left `frames` at 1.
    pub fn frame_count(&self) -> u32 {
        match (&self.file, self.builtin) {
            (None, Some(b)) if self.frames <= 1 => b.shape().0,
            _ => self.frames.max(1),
        }
    }
}

/// What a widget is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WidgetKind {
    Knob,
    Slider,
    Menu,
    Button,
    Switch,
    Label,
    Image,
    Keyboard,
    /// A kind this build does not know (a later skin): kept, not drawn.
    Other(String),
}

impl WidgetKind {
    pub fn name(&self) -> &str {
        match self {
            WidgetKind::Knob => "knob",
            WidgetKind::Slider => "slider",
            WidgetKind::Menu => "menu",
            WidgetKind::Button => "button",
            WidgetKind::Switch => "switch",
            WidgetKind::Label => "label",
            WidgetKind::Image => "image",
            WidgetKind::Keyboard => "keyboard",
            WidgetKind::Other(s) => s,
        }
    }
    pub fn from_name(s: &str) -> Self {
        match s {
            "knob" => WidgetKind::Knob,
            "slider" => WidgetKind::Slider,
            "menu" => WidgetKind::Menu,
            "button" => WidgetKind::Button,
            "switch" => WidgetKind::Switch,
            "label" => WidgetKind::Label,
            "image" => WidgetKind::Image,
            "keyboard" => WidgetKind::Keyboard,
            other => WidgetKind::Other(other.into()),
        }
    }
    /// Kinds that move a control (a label may show one, but never moves it).
    pub fn drives_control(&self) -> bool {
        matches!(
            self,
            WidgetKind::Knob
                | WidgetKind::Slider
                | WidgetKind::Menu
                | WidgetKind::Button
                | WidgetKind::Switch
        )
    }
}

impl Serialize for WidgetKind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for WidgetKind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Ok(WidgetKind::from_name(&String::deserialize(d)?))
    }
}

impl JsonSchema for WidgetKind {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "WidgetKind".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "enum": ["knob", "slider", "menu", "button", "switch", "label", "image", "keyboard"]
        })
    }
}

/// Horizontal text alignment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

/// A keyboard colour range: keys `lo..=hi` drawn in `color`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct KeyColor {
    pub lo: u8,
    pub hi: u8,
    pub color: SkinColor,
}

/// One widget: where it is, what it shows and which control it moves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SkinWidget {
    pub kind: WidgetKind,
    /// Top-left corner and size, in skin pixels.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The control it shows and moves, by name (`[[control]] name`). Knobs, sliders, menus,
    /// buttons and switches need one; a label with one shows the control's value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control: Option<String>,
    /// The image or strip: a knob or slider picks its frame from the control's normalised
    /// value, a button or switch uses frame 0 off and the last frame on, a menu frame per
    /// item; an image widget draws it still.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<SkinImage>,
    /// One image per value of the control instead of frames of one strip: a switch's off
    /// and on, a menu's or stepped button's items (DecentSampler image buttons). The value
    /// picks the image (rounded, clamped to the list).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<SkinImage>,
    /// Drawn instead of `image` while the pointer is over the widget (same frames).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<SkinImage>,
    /// Drawn instead of `image` while the widget is held or dragged (same frames).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pressed: Option<SkinImage>,
    /// Text: a label's words, a button's caption. A menu shows its current item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Text size, skin pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_size: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_color: Option<SkinColor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    /// A plain fill behind the widget (a menu's box, a label's panel).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<SkinColor>,
    /// Keyboard: the keys shown, inclusive. Absent = the instrument's playable range and
    /// keyswitches.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<[u8; 2]>,
    /// Keyboard: colour ranges drawn over the keys (DecentSampler `<keyboard><color>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<KeyColor>,
    /// Keyboard: the colour of keyswitch keys (default: the articulation's own colour).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyswitch_color: Option<SkinColor>,
    /// Keyboard: the colour marking the playable range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range_color: Option<SkinColor>,
    /// Keyboard: the colour of the active articulation's keyswitch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_color: Option<SkinColor>,
    #[serde(flatten)]
    #[schemars(skip)]
    pub extra: SkinExtra,
}

impl SkinWidget {
    /// A widget of `kind` at `x, y` with size `w × h` and nothing else.
    pub fn new(kind: WidgetKind, x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            kind,
            x,
            y,
            width: w,
            height: h,
            control: None,
            image: None,
            states: Vec::new(),
            hover: None,
            pressed: None,
            text: None,
            text_size: None,
            text_color: None,
            align: None,
            background_color: None,
            keys: None,
            colors: Vec::new(),
            keyswitch_color: None,
            range_color: None,
            active_color: None,
            extra: SkinExtra::new(),
        }
    }
    /// The same widget moving `control`.
    pub fn with_control(mut self, control: &str) -> Self {
        self.control = Some(control.into());
        self
    }
    /// The same widget drawing `image`.
    pub fn with_image(mut self, image: SkinImage) -> Self {
        self.image = Some(image);
        self
    }
    /// The images the widget draws, in order: `image`, `states`, `hover`, `pressed`.
    pub fn images(&self) -> impl Iterator<Item = &SkinImage> {
        self.image
            .iter()
            .chain(self.states.iter())
            .chain(self.hover.iter())
            .chain(self.pressed.iter())
    }
    fn images_mut(&mut self) -> impl Iterator<Item = &mut SkinImage> {
        self.image
            .iter_mut()
            .chain(self.states.iter_mut())
            .chain(self.hover.iter_mut())
            .chain(self.pressed.iter_mut())
    }
}

/// An instrument's panel: its size, background and widgets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Skin {
    /// Panel size in skin pixels (1..=4096 each). The panel scales to the window keeping
    /// this aspect ratio.
    pub width: f32,
    pub height: f32,
    /// Fill under the background image (default black).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_color: Option<SkinColor>,
    /// Drawn stretched over the whole panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<SkinImage>,
    /// The widgets, drawn in order (later ones on top). At most 512.
    #[serde(
        default,
        rename = "widget",
        alias = "widgets",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub widgets: Vec<SkinWidget>,
    #[serde(flatten)]
    #[schemars(skip)]
    pub extra: SkinExtra,
}

impl Skin {
    /// An empty panel of `width × height`.
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            width,
            height,
            background_color: None,
            background: None,
            widgets: Vec::new(),
            extra: SkinExtra::new(),
        }
    }

    /// Every image the skin draws (background first, then each widget's).
    pub fn images(&self) -> impl Iterator<Item = &SkinImage> {
        self.background
            .iter()
            .chain(self.widgets.iter().flat_map(|w| w.images()))
    }

    /// Every image file the skin names, once each, in first-use order.
    pub fn files(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for f in self.images().filter_map(|i| i.file.as_ref()) {
            if !out.contains(f) {
                out.push(f.clone());
            }
        }
        out
    }

    /// Renames image files (`old -> new`), after a copy gave one a new name.
    pub fn rename_files(&mut self, map: &BTreeMap<String, String>) {
        let fix = |i: &mut SkinImage| {
            if let Some(f) = &mut i.file
                && let Some(n) = map.get(f)
            {
                *f = n.clone();
            }
        };
        if let Some(b) = &mut self.background {
            fix(b);
        }
        for w in &mut self.widgets {
            for i in w.images_mut() {
                fix(i);
            }
        }
    }

    /// The widgets that show control `name`, with their index.
    pub fn widgets_of<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = (usize, &'a SkinWidget)> {
        self.widgets
            .iter()
            .enumerate()
            .filter(move |(_, w)| w.control.as_deref() == Some(name))
    }
}

/// Whether `p` is a skin path: relative, forward slashes, no `..`, empty or `.` parts, no
/// drive, inside `ui/`.
pub fn skin_path_ok(p: &str) -> bool {
    p.starts_with("ui/")
        && !p.contains('\\')
        && !p.contains(':')
        && p.split('/').all(|c| !c.is_empty() && c != ".." && c != ".")
}

fn finite_in(v: f32, lo: f32, hi: f32) -> bool {
    v.is_finite() && (lo..=hi).contains(&v)
}

fn validate_image(what: &str, i: &SkinImage) -> ModelResult<()> {
    if let Some(f) = &i.file
        && !skin_path_ok(f)
    {
        return bad(format!(
            "{what}: image {f:?} must be a path under ui/ (relative, forward slashes, no ..)"
        ));
    }
    if i.file.is_none() && i.builtin.is_none() {
        return bad(format!("{what}: an image needs a file or a builtin"));
    }
    if !(1..=MAX_STRIP_FRAMES).contains(&i.frames) {
        return bad(format!(
            "{what}: frames {} outside 1..={MAX_STRIP_FRAMES}",
            i.frames
        ));
    }
    Ok(())
}

/// The hard rules of a skin: paths inside `ui/`, finite sizes within the caps, at most
/// [`MAX_SKIN_WIDGETS`] widgets, strips of 1..=[`MAX_STRIP_FRAMES`] frames, keys 0..=127.
/// Everything else (unknown controls and kinds, missing images) is a warning:
/// [`skin_warnings`].
pub fn validate_skin(s: &Skin) -> ModelResult<()> {
    if !finite_in(s.width, 1.0, MAX_SKIN_SIDE) || !finite_in(s.height, 1.0, MAX_SKIN_SIDE) {
        return bad(format!(
            "skin size {} x {} outside 1..={MAX_SKIN_SIDE}",
            s.width, s.height
        ));
    }
    if let Some(b) = &s.background {
        validate_image("background", b)?;
    }
    if s.widgets.len() > MAX_SKIN_WIDGETS {
        return bad(format!(
            "{} widgets: at most {MAX_SKIN_WIDGETS}",
            s.widgets.len()
        ));
    }
    for (n, w) in s.widgets.iter().enumerate() {
        let what = format!("widget {n} ({})", w.kind.name());
        let lim = MAX_SKIN_SIDE * 2.0;
        if !finite_in(w.x, -lim, lim)
            || !finite_in(w.y, -lim, lim)
            || !finite_in(w.width, 0.0, lim)
            || !finite_in(w.height, 0.0, lim)
        {
            return bad(format!("{what}: position or size out of range"));
        }
        for i in w.images() {
            validate_image(&what, i)?;
        }
        if let Some(t) = &w.text
            && t.len() > MAX_SKIN_TEXT
        {
            return bad(format!("{what}: text longer than {MAX_SKIN_TEXT} bytes"));
        }
        if let Some(sz) = w.text_size
            && !finite_in(sz, 1.0, 512.0)
        {
            return bad(format!("{what}: text_size {sz} outside 1..=512"));
        }
        if let Some([lo, hi]) = w.keys
            && (lo > hi || hi > 127)
        {
            return bad(format!(
                "{what}: keys {lo}..{hi} must be 0..=127, low first"
            ));
        }
        if w.states.len() > MAX_STRIP_FRAMES as usize {
            return bad(format!("{what}: at most {MAX_STRIP_FRAMES} state images"));
        }
        if w.colors.len() > MAX_KEY_COLORS {
            return bad(format!("{what}: at most {MAX_KEY_COLORS} colour ranges"));
        }
        for c in &w.colors {
            if c.lo > c.hi || c.hi > 127 {
                return bad(format!(
                    "{what}: colour range {}..{} must be 0..=127, low first",
                    c.lo, c.hi
                ));
            }
        }
    }
    Ok(())
}

/// What the skin of `inst` cannot show, in plain words: widgets naming a control the
/// instrument lacks, controlled widgets without a control, unknown widget kinds, image files
/// not listed in the instrument's `ui` files, a `ui/skin.toml` that did not load. Missing or
/// unreadable image files are the renderer's warnings (it is the one that reads them).
pub fn skin_warnings(inst: &HausInstrument) -> Vec<String> {
    let mut out = Vec::new();
    let Some(s) = &inst.skin else {
        if inst.ui.iter().any(|u| u == SKIN_FILE) {
            out.push(format!(
                "{SKIN_FILE} could not be read: the generic panel is shown"
            ));
        }
        return out;
    };
    for (n, w) in s.widgets.iter().enumerate() {
        let kind = w.kind.name();
        if let WidgetKind::Other(k) = &w.kind {
            out.push(format!(
                "widget {n}: kind {k:?} is not known to this build; not drawn"
            ));
            continue;
        }
        match &w.control {
            Some(c) if inst.control_named(c).is_none() => out.push(format!(
                "widget {n} ({kind}): no control named {c:?}; not drawn"
            )),
            None if w.kind.drives_control() => {
                out.push(format!("widget {n} ({kind}) names no control; not drawn"))
            }
            _ => {}
        }
    }
    for f in s.files() {
        if !inst.ui.contains(&f) {
            out.push(format!(
                "image {f} is not one of the instrument's ui files; it may not be found"
            ));
        }
    }
    out
}

impl HausInstrument {
    /// Where a `ui` file (`ui/knob.png`) lives: under [`HausInstrument::ui_folder`], else
    /// [`HausInstrument::folder`] (relative to the project folder unless absolute).
    pub fn ui_reference(&self, file: &str) -> String {
        match self.ui_folder.as_ref().or(self.folder.as_ref()) {
            Some(dir) if !dir.is_empty() => {
                format!("{}/{}", dir.trim_end_matches(['/', '\\']), file)
            }
            _ => file.to_string(),
        }
    }
}

fn bad<T>(msg: String) -> ModelResult<T> {
    Err(ModelError::Invalid(msg))
}
