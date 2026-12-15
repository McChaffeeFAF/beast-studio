//! The Beast Sampler instrument model (M3/T0).
//!
//! A [`HausInstrument`] is a multi-sample instrument: [`Zone`]s (one sample each, mapped to a
//! key and velocity range) collected in [`Group`]s (shared envelopes, filter, LFOs, voice
//! limits, round robin, output bus, effects), plus [`Articulation`]s (keyswitches), a
//! [modulation matrix](ModRoute) and global [`InstrumentSettings`].
//!
//! # Where it lives
//!
//! The model is project data, so it is undoable, patchable and editable by agents through
//! `ph-commands` like everything else. Instruments sit in [`Project::instruments`]; a channel
//! plays one through [`InstrumentSpec::MultiSampler`]`{ instrument: Some(id) }`. Like an
//! automation clip's points, an instrument's groups and zones are **their own objects**:
//!
//! | object | path | value |
//! |---|---|---|
//! | instrument | `instrument/<i>` | [`HausInstrument`] without groups and zones |
//! | group | `instrument/<i>/group/<g>` | [`Group`] |
//! | zone | `instrument/<i>/zone/<z>` | [`Zone`] |
//! | control (M3b) | `instrument/<i>/control/<c>` | [`Control`] |
//! | script (M3b) | `instrument/<i>/script` | [`InstrumentScript`] |
//!
//! so moving one zone is one small patch, and two authors editing different zones never
//! conflict. Group, zone and control ids are unique across the project and never reused.
//!
//! # Controls (M3b contract 2)
//!
//! A [`Control`] is a knob, slider, menu, button, switch or label the instrument exposes. Its
//! numeric id is the stable handle agents use; its [`Control::name`] is the handle scripts
//! and skins use (unique in the instrument). Its [`Control::value`] is the model value (the
//! knob position); automation drives it as the channel parameter `ctl.<id>`
//! ([`control_param_id`]), and a controller lane or live controller drives it through
//! [`Control::cc`]. [`ControlBinding`]s map the value onto instrument, group or zone
//! parameters and script variables.
//!
//! # Units
//!
//! Keys are MIDI keys (60 = C4). Velocity ranges are MIDI velocities 0..=127, inclusive; the
//! engine's 0..1 velocity maps to `round(v × 127)`. Times are seconds, levels decibels
//! (`*_db`), pitch offsets semitones (`tune`) and cents (`fine`, modulation depths), pan
//! -1..=1, sample positions frames **of the sample file** at its own rate, controller values
//! normalised 0..=1 (MIDI value / 127).
//!
//! # Invariants (enforced by [`crate::set`])
//!
//! - a zone's group belongs to the same instrument; a zone's registry sample exists;
//! - a group's articulations and a modulation route's group exist in its instrument;
//! - a control's binding targets (group, zone) exist in its instrument, and control names are
//!   unique in it;
//! - an instrument is deleted only when it has no groups, zones, controls or script and no
//!   channel plays it; a group only when no zone, route or control binding uses it; a zone
//!   only when no control binding uses it; a registry sample only when no zone plays it;
//! - ranges are ordered (`lo <= hi`), loops lie inside the played range, levels are finite.

use crate::*;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Version of the instrument model. Saved in native instrument files (`instrument.toml`
/// `version`, see `docs/formats/haus-instrument.md`); projects carry the model under the
/// project's own `format_version`. Version 2 (M3b): controls, scripts, the `ui/` file list,
/// controller-triggered zones, the `first` and `legato` triggers and the `amplitude` route.
pub const INSTRUMENT_MODEL_VERSION: u32 = 2;

/// Most output buses an instrument may use: the main output (0) plus 15 extra stereo outs.
pub const MAX_OUTPUT_BUSES: u32 = 16;

/// A Beast Sampler instrument. See the module docs for the object layout.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct HausInstrument {
    pub id: InstrumentId,
    pub name: String,
    /// The folder that [`SampleRef::File`] paths resolve against: a project-relative path
    /// (`instruments/<name>`, after "collect into project"), or an absolute path inside an
    /// allowed library folder (a linked library). `None` = the project folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(default)]
    pub settings: InstrumentSettings,
    /// Keyswitched / CC-switched articulations. Empty = no articulations: every group plays.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub articulations: Vec<Articulation>,
    /// The modulation matrix, applied in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modulation: Vec<ModRoute>,
    /// Where the instrument came from. `None` = made in Beast Studio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<InstrumentSource>,
    /// What an importer approximated, skipped or kept without using.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub import_notes: Vec<ImportNote>,
    /// Opaque data importers keep for later milestones (M3b: scripts, skins), keyed
    /// `<format>.<what>` (e.g. `ksp.script`, `dspreset.ui`). Never interpreted in M3.
    /// `ksp.script` becomes the instrument's [`InstrumentScript`] through
    /// [`ksp_script_from_extra`] (M3b contract 5).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, String>,
    /// The instrument's skin files (M3b): paths under `ui/` (`ui/panel.png`), relative to
    /// [`HausInstrument::ui_folder`] (else [`HausInstrument::folder`]). The layout itself is
    /// [`HausInstrument::skin`]; in an instrument folder it is the file `ui/skin.toml`
    /// ([`SKIN_FILE`]), which is listed here only when it could not be read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ui: Vec<String>,
    /// Where the `ui` files resolve when they do not live beside the samples (M3b/T4): a
    /// project-relative folder (`instruments/<name>`) or an absolute one. Set when an
    /// imported library plays its samples in place (linked) while its skin images were
    /// copied into the project. `None` = [`HausInstrument::folder`]. Project data only:
    /// never in an instrument file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_folder: Option<String>,
    /// The instrument's panel layout (M3b/T4), drawn in its window in place of the generic
    /// panel. Part of the instrument's own patch value (`sampler.skin_set`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skin: Option<Skin>,
    /// Controls by id (M3b). Separate objects (`instrument/<i>/control/<c>`): never inside
    /// the instrument's own patch value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub controls: BTreeMap<ControlId, Control>,
    /// The instrument's script (M3b). A separate object (`instrument/<i>/script`): never
    /// inside the instrument's own patch value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<InstrumentScript>,
    /// Groups by id. Separate objects (`instrument/<i>/group/<g>`): never inside the
    /// instrument's own patch value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<GroupId, Group>,
    /// Zones by id. Separate objects (`instrument/<i>/zone/<z>`): never inside the
    /// instrument's own patch value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub zones: BTreeMap<ZoneId, Zone>,
}

/// Whole-instrument settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct InstrumentSettings {
    /// Output level, dB (-144..=24).
    pub volume_db: f32,
    /// -1..=1.
    pub pan: f32,
    /// Whole-instrument transpose, semitones (-48..=48).
    pub transpose: i32,
    /// Whole-instrument fine tune, cents (-100..=100).
    pub tune_cents: f32,
    /// Most voices at once across all groups (1..=1024).
    pub voice_limit: u32,
    /// Pitch-bend range up and down, semitones (0..=48).
    pub bend_up: f32,
    pub bend_down: f32,
    /// The articulation active before any keyswitch is played. `None` = the first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_articulation: Option<ArticulationId>,
    /// Frames of each sample held in memory for instant starts (the rest streams from
    /// disk). `None` = the engine default (`ph_sampler::DEFAULT_PRELOAD_FRAMES`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preload_frames: Option<u32>,
    /// Controller values the instrument starts with (and returns to when all notes are
    /// reset). SFZ `set_ccN` maps here. A controller lane or a live controller moves them as
    /// usual.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub initial_cc: Vec<InitialCc>,
}

/// A controller's starting value ([`InstrumentSettings::initial_cc`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InitialCc {
    /// Controller number, 0..=127.
    pub controller: u8,
    /// Starting value, 0..=1.
    pub value: f32,
}

impl Default for InstrumentSettings {
    fn default() -> Self {
        Self {
            volume_db: 0.0,
            pan: 0.0,
            transpose: 0,
            tune_cents: 0.0,
            voice_limit: 256,
            bend_up: 2.0,
            bend_down: 2.0,
            default_articulation: None,
            preload_frames: None,
            initial_cc: Vec::new(),
        }
    }
}

/// Provenance of an imported instrument.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InstrumentSource {
    /// `native`, `sfz`, `sf2`, `sf3`, `dspreset`, `exs`, or the format id of an importer
    /// registered through the importer hook.
    pub format: String,
    /// The file it was read from, as given to the importer.
    pub file: String,
    /// Version of the importer that read it (bumped when an importer changes what it maps).
    pub importer_version: u32,
}

/// One thing an importer could not carry over exactly.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ImportNote {
    pub kind: ImportNoteKind,
    /// What it concerns: an opcode, chunk or feature name (`opcode:amp_velcurve_64`).
    pub what: String,
    /// Plain words for a musician.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
    /// How many times it occurred (1 = once).
    #[serde(default = "one_u32")]
    pub count: u32,
}

fn one_u32() -> u32 {
    1
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ImportNoteKind {
    /// Mapped to the nearest thing the sampler has.
    Approximated,
    /// Dropped.
    Skipped,
    /// Kept as data but not used yet (scripts and UI until M3b).
    Kept,
}

/// A keyswitched or controller-switched articulation (sustain, staccato, ...). Groups join
/// articulations through [`Group::articulations`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Articulation {
    pub id: ArticulationId,
    pub name: String,
    pub trigger: ArticulationTrigger,
    /// Colour of its key on the keyboard strip, 0xRRGGBB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
}

/// What selects an articulation. Saved as `{ "kind": "key", "key": 24 }` or
/// `{ "kind": "cc", "controller": 32, "lo": 0.5, "hi": 1.0 }`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ArticulationTrigger {
    /// A keyswitch: playing `key` selects it (latching). The key itself makes no sound.
    Key { key: u8 },
    /// A controller in `lo..=hi` (normalised 0..=1) selects it.
    Cc { controller: u8, lo: f32, hi: f32 },
}

/// One row of the modulation matrix: `target += depth × curve(source)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ModRoute {
    pub source: ModSource,
    pub target: ModTarget,
    /// In the target's unit at full source (see [`ModTarget`]).
    pub depth: f32,
    #[serde(default)]
    pub curve: ModCurve,
    /// Only voices of this group. `None` = every group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<GroupId>,
}

/// A modulation source. Unipolar sources run 0..=1, bipolar ones -1..=1. Saved as
/// `{ "kind": "velocity" }`, `{ "kind": "cc", "controller": 1 }`, ...
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModSource {
    /// Note velocity, 0..=1.
    Velocity,
    /// Note key, (key - 60) / 64: -0.94..=1.05, bipolar around C4.
    Key,
    /// A MIDI controller, 0..=1.
    Cc { controller: u8 },
    /// Channel pitch bend, -1..=1.
    PitchBend,
    /// Channel pressure, 0..=1.
    Aftertouch,
    /// Polyphonic pressure of the voice's note, 0..=1.
    PolyPressure,
    /// The group's LFO number `index` (0-based), -1..=1.
    Lfo { index: u8 },
    /// The group's amp envelope (0) or filter envelope (1), 0..=1.
    Envelope { index: u8 },
    /// A random value drawn once per note, 0..=1 (seeded: see `ph_sampler`).
    Random,
}

/// A modulation target and the unit of [`ModRoute::depth`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModTarget {
    /// Cents.
    Pitch,
    /// Decibels.
    Volume,
    /// Pan units (-1..=1 is the full width).
    Pan,
    /// Filter cutoff, cents.
    Cutoff,
    /// Filter resonance, dB.
    Resonance,
    /// Sample start offset, frames of the file.
    SampleStart,
    /// Linear gain (M3b; SFZ `amplitude_onccN`, the volume route controls need). Each route
    /// multiplies the voice's gain by `max(0, 1 + depth × (curve(source) − 1))`: with depth 1
    /// the gain follows the source (0 at 0, unchanged at full), with depth 0.5 it runs
    /// 0.5..=1. Not summed with other routes: every amplitude route multiplies.
    /// Plays from M3b/T2 (before that the sampler left it out and warned).
    Amplitude,
}

/// How a source value is shaped before scaling by depth.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ModCurve {
    #[default]
    Linear,
    /// x² (slow start).
    Convex,
    /// √x (fast start).
    Concave,
    /// 0 below one half, 1 from one half.
    Switch,
}

/// Inclusive key range. Saved as a pair: `[lo, hi]`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct KeyRange {
    pub lo: u8,
    pub hi: u8,
}

/// Inclusive MIDI velocity range, 0..=127. Saved as a pair: `[lo, hi]`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VelRange {
    pub lo: u8,
    pub hi: u8,
}

macro_rules! pair_range {
    ($t:ident, $what:literal) => {
        impl Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                [self.lo, self.hi].serialize(s)
            }
        }

        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let [lo, hi] = <[u8; 2]>::deserialize(d)?;
                Ok(Self { lo, hi })
            }
        }

        impl JsonSchema for $t {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($t).into()
            }

            fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "type": "array",
                    "description": concat!("Inclusive ", $what, " range [lo, hi], 0..=127"),
                    "items": { "type": "integer", "minimum": 0, "maximum": 127 },
                    "minItems": 2,
                    "maxItems": 2
                })
            }
        }
    };
}

pair_range!(KeyRange, "key");
pair_range!(VelRange, "MIDI velocity");

impl KeyRange {
    pub const ALL: KeyRange = KeyRange { lo: 0, hi: 127 };
    pub fn contains(&self, key: u8) -> bool {
        (self.lo..=self.hi).contains(&key)
    }
}

impl VelRange {
    pub const ALL: VelRange = VelRange { lo: 0, hi: 127 };
    pub fn contains(&self, vel: u8) -> bool {
        (self.lo..=self.hi).contains(&vel)
    }
}

impl Default for KeyRange {
    fn default() -> Self {
        Self::ALL
    }
}

impl Default for VelRange {
    fn default() -> Self {
        Self::ALL
    }
}

/// Where a zone's audio comes from. Saved as a bare value: a number is a registry sample
/// id, a string a file path (`"sample": 3`, `"sample": "samples/C4.wav"`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SampleRef {
    /// An entry of the project's sample registry (`sample/<id>`).
    Registry(SampleId),
    /// A path relative to the instrument's [`HausInstrument::folder`] (forward slashes),
    /// e.g. `samples/piano_C4_f.wav`.
    File(String),
}

/// One mapped sample.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Zone {
    pub id: ZoneId,
    /// The group it belongs to (same instrument).
    pub group: GroupId,
    pub sample: SampleRef,
    #[serde(default)]
    pub keys: KeyRange,
    #[serde(default)]
    pub velocity: VelRange,
    /// The key that plays the sample at its recorded pitch.
    pub root_key: u8,
    /// Semitones, -48..=48.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub tune: i32,
    /// Cents, -100..=100.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub fine: f32,
    /// dB, -144..=24.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub volume_db: f32,
    /// -1..=1.
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub pan: f32,
    /// First frame played.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub start: u64,
    /// One past the last frame played. `None` = the end of the file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "loop")]
    pub looping: Option<ZoneLoop>,
    /// Plays the (start..end) range backwards. Loops still run forwards in the file.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reverse: bool,
    #[serde(default)]
    pub trigger: ZoneTrigger,
    /// Ignores note-off: the zone plays to its end (drums).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub one_shot: bool,
    /// Release trigger only: level falls by this many dB per second the note was held
    /// (0 = no decay).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub release_decay_db: f32,
    /// Position in its group's round-robin cycle, 0-based. `None` = plays every time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub round_robin: Option<u32>,
    /// Plays only while every condition holds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cc_conditions: Vec<CcCondition>,
    /// Velocity and controller crossfades (layer blending).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub crossfades: Vec<Crossfade>,
    /// A controller-triggered zone (M3b; SFZ `on_loccN`/`on_hiccN`, DecentSampler
    /// `onLoCCN`/`onHiCCN`): the zone starts when the controller moves into `lo..=hi`, not on
    /// a note; it plays at its root key with the last note velocity (or full velocity when no
    /// note was played). Played since M3b/T3, as a one-shot that ignores the zone's loop.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cc_trigger: Option<CcTrigger>,
}

/// What starts a controller-triggered zone ([`Zone::cc_trigger`]): `controller` moving into
/// `lo..=hi` (normalised 0..=1) from outside it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CcTrigger {
    pub controller: u8,
    pub lo: f32,
    pub hi: f32,
}

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}
fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}
fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

/// When a zone sounds.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ZoneTrigger {
    /// On note-on.
    #[default]
    Attack,
    /// On note-off (release samples), with the note's velocity.
    Release,
    /// On note-on, only when no other key is held (M3b; SFZ `trig=first`; played since
    /// M3b/T3).
    First,
    /// On note-on, only while another key is held (M3b; SFZ `trig=legato`; played since
    /// M3b/T3).
    Legato,
}

/// A sample loop, in frames of the file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ZoneLoop {
    #[serde(default)]
    pub mode: LoopMode,
    pub start: u64,
    /// One past the last looped frame.
    pub end: u64,
    /// Crossfade length before `end`, frames (0 = none).
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub crossfade: u64,
    /// What happens at note-off: keep looping through the release (`continue`), or leave
    /// the loop and play on to the zone's end (`exit`, a sustain loop).
    #[serde(default)]
    pub on_release: LoopRelease,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoopMode {
    #[default]
    Forward,
    PingPong,
    /// Plays forward to the loop end, then runs the loop region backwards, over and over.
    Backward,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LoopRelease {
    #[default]
    Continue,
    Exit,
}

/// A controller condition: the zone plays while `controller` is in `lo..=hi` (0..=1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct CcCondition {
    pub controller: u8,
    pub lo: f32,
    pub hi: f32,
}

/// A crossfade over velocity or a controller: gain rises from 0 at `in_lo` to 1 at `in_hi`
/// and falls from 1 at `out_lo` to 0 at `out_hi` (all 0..=1, `in_lo <= in_hi <= out_lo <=
/// out_hi`; equal ends mean no fade on that side).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Crossfade {
    pub source: CrossfadeSource,
    pub in_lo: f32,
    pub in_hi: f32,
    pub out_lo: f32,
    pub out_hi: f32,
    #[serde(default)]
    pub curve: CrossfadeCurve,
}

/// Saved as `{ "kind": "velocity" }` or `{ "kind": "cc", "controller": 1 }`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CrossfadeSource {
    Velocity,
    Cc { controller: u8 },
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum CrossfadeCurve {
    /// Equal power (constant loudness).
    #[default]
    Power,
    /// Linear gain.
    Gain,
}

/// Settings shared by a set of zones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    #[serde(default)]
    pub color: Color,
    #[serde(default)]
    pub amp_env: Envelope,
    /// Drives the filter cutoff by [`Filter::env_depth`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_env: Option<Envelope>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Filter>,
    /// LFOs; routed through the modulation matrix ([`ModSource::Lfo`]). At most 4.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lfos: Vec<Lfo>,
    /// Most voices this group plays at once. `None` = only the instrument's limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice_limit: Option<u32>,
    #[serde(default)]
    pub stealing: StealMode,
    #[serde(default)]
    pub polyphony: Polyphony,
    /// Glide time between notes of a mono or legato group, seconds (0 = off).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub portamento: f32,
    #[serde(default)]
    pub round_robin: RoundRobinMode,
    /// Output bus: 0 = the main output, 1.. = extra outputs (multi-out), below
    /// [`MAX_OUTPUT_BUSES`].
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub output: u32,
    /// Insert chain of built-in effects, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<GroupEffect>,
    /// The articulations this group plays in. Empty = all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub articulations: Vec<ArticulationId>,
    /// Group-level volume, dB (-144..=24).
    #[serde(default, skip_serializing_if = "is_zero_f32")]
    pub volume_db: f32,
    /// Opaque importer data for M3b (script text, UI controls), as on the instrument.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra: BTreeMap<String, String>,
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

/// A DAHDSR envelope. Times in seconds (0..=60), sustain level 0..=1 (linear).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Envelope {
    pub delay: f32,
    pub attack: f32,
    pub hold: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
}

impl Default for Envelope {
    fn default() -> Self {
        Self {
            delay: 0.0,
            attack: 0.0,
            hold: 0.0,
            decay: 0.0,
            sustain: 1.0,
            release: 0.001,
        }
    }
}

/// A group filter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Filter {
    pub kind: FilterKind,
    /// Hz, 10..=22000.
    pub cutoff: f32,
    /// dB, 0..=40.
    #[serde(default)]
    pub resonance: f32,
    /// Cutoff follows the key: cents per key above C4 (0..=1200; 100 = full tracking).
    #[serde(default)]
    pub key_track: f32,
    /// Filter-envelope depth, cents (-9600..=9600).
    #[serde(default)]
    pub env_depth: f32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilterKind {
    LowPass12,
    LowPass24,
    HighPass12,
    HighPass24,
    BandPass,
    Notch,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Lfo {
    #[serde(default)]
    pub shape: LfoShape,
    /// Hz, 0.01..=100.
    pub rate: f32,
    /// Seconds before it starts.
    #[serde(default)]
    pub delay: f32,
    /// Seconds to fade in after the delay.
    #[serde(default)]
    pub fade: f32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LfoShape {
    #[default]
    Sine,
    Triangle,
    Square,
    SawUp,
    SawDown,
    /// Sample and hold (seeded).
    Random,
}

/// Which voice gives way when a limit is reached.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StealMode {
    /// The voice that started first.
    #[default]
    Oldest,
    /// The quietest voice.
    Quietest,
    /// The newest voice.
    Newest,
    /// None: the new note does not sound.
    None,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Polyphony {
    #[default]
    Poly,
    /// One note at a time; a new note retriggers.
    Mono,
    /// One note at a time; an overlapping note glides without retriggering.
    Legato,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoundRobinMode {
    /// Positions 0, 1, 2, ... in turn.
    #[default]
    Sequential,
    /// A seeded random position, never the same one twice in a row when there are two or
    /// more.
    Random,
}

/// A built-in effect in a group's insert chain (same ids and parameters as mixer effects:
/// `EffectSpec::Builtin`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GroupEffect {
    /// Built-in effect id (`eq`, `compressor`, `reverb`, ...).
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub bypass: bool,
    /// Dry/wet 0..=1.
    #[serde(default = "one_f32")]
    pub mix: f32,
}

fn one_f32() -> f32 {
    1.0
}

// ------------------------------------------------------------------------- controls (M3b)

/// Most controls one instrument may have.
pub const MAX_CONTROLS: usize = 512;
/// Most bindings one control may have.
pub const MAX_BINDINGS: usize = 32;

/// An instrument control (M3b contract 2). See the module docs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Control {
    pub id: ControlId,
    /// The name scripts, skins and agents use: ASCII letters, digits and `_`, not starting
    /// with a digit, 1..=64 bytes, unique in the instrument (case-sensitive). Stable: renaming
    /// a control breaks the scripts and skins that name it.
    pub name: String,
    /// The text shown on the panel. Empty = the name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub kind: ControlKind,
    /// The value range. Menus run `0..=labels - 1` (whole numbers), buttons and switches
    /// `0..=1`; a label shows text only (`0..=0`).
    pub min: f32,
    pub max: f32,
    /// Where it starts (`min..=max`) and returns to on "reset to default".
    pub default: f32,
    /// The model value: where the control is now (`min..=max`). Automation of
    /// `channel/<c>/param/ctl.<id>` overrides it while it plays.
    pub value: f32,
    #[serde(default)]
    pub display: ControlDisplay,
    /// What it moves, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bindings: Vec<ControlBinding>,
    /// A MIDI controller (0..=127) that moves it, live or from a controller lane: controller
    /// value 0..=1 maps to `min..=max`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cc: Option<u8>,
}

/// The kind of control, which sets how it is drawn and what its value means.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind {
    Knob,
    Slider,
    /// A list of choices ([`ControlDisplay::labels`]); the value is the chosen index.
    Menu,
    /// Momentary: 1 while pressed, 0 otherwise.
    Button,
    /// On (1) or off (0).
    Switch,
    /// Text only: no value, no bindings.
    Label,
}

/// How a control's value is shown.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ControlDisplay {
    pub unit: ControlUnit,
    /// Number of positions for a stepped knob or slider (at least 2). `None` = continuous.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<u32>,
    /// Menu item names, in value order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
}

/// The unit a control's value is shown in.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ControlUnit {
    #[default]
    None,
    Db,
    Percent,
    Seconds,
    Milliseconds,
    Hz,
    Semitones,
    Cents,
    Pan,
}

/// Most points a binding's table may have.
pub const MAX_BINDING_POINTS: usize = 64;

/// One thing a control moves. With `x` the control's value normalised over its range
/// (0 at `min`, 1 at `max`), the target gets:
/// - `linear` (the default): `from + (to − from) × x` (`from > to` inverts);
/// - `exponential`: `from × (to / from)^x`, even steps in ratio (cutoffs, times); `from` and
///   `to` are both above 0;
/// - with `points` (a table, 2..=64 `[x, value]` pairs, `x` rising over 0..=1): piecewise
///   linear between the points, held at the first and last value outside them (`curve`,
///   `from` and `to` are then unused; importers set them to the first and last value).
///
/// How bindings to one target combine (M3b/T2): `gain` bindings multiply; every other
/// parameter takes the value of the last binding to it, in control id order and then
/// binding order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ControlBinding {
    pub target: BindingTarget,
    pub from: f32,
    pub to: f32,
    /// How `x` maps between `from` and `to` (M3b/T2).
    #[serde(default, skip_serializing_if = "BindCurve::is_linear")]
    pub curve: BindCurve,
    /// A table instead of `from..to` (M3b/T2): `[x, value]` pairs, `x` rising over 0..=1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[f32; 2]>,
}

/// How a binding maps the control's normalised value (see [`ControlBinding`]).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BindCurve {
    #[default]
    Linear,
    /// Even steps in ratio: `from × (to / from)^x`.
    Exponential,
}

impl BindCurve {
    pub fn is_linear(&self) -> bool {
        *self == BindCurve::Linear
    }
}

/// What a binding moves. Saved as `{ "kind": "group", "group": 3, "param": "gain" }`,
/// `{ "kind": "script", "variable": "humanize" }`, ...
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BindingTarget {
    /// A whole-instrument parameter.
    Instrument { param: BindParam },
    /// A parameter of one group of the instrument.
    Group { group: GroupId, param: BindParam },
    /// A parameter of one zone of the instrument (`gain`, `volume`, `pan`, `tune`, `fine`).
    Zone { zone: ZoneId, param: BindParam },
    /// The rate (Hz) or depth (a factor on every modulation route whose source is this
    /// LFO; 1 = as saved) of one of a group's LFOs (M3b/T2).
    Lfo {
        group: GroupId,
        lfo: u8,
        param: LfoParam,
    },
    /// A parameter of one slot of a group's insert chain (M3b/T2): `slot` is the index in
    /// [`Group::effects`], `param` the effect's parameter id (as `mixer.set_effect_param`
    /// takes it), in that parameter's own unit.
    Effect {
        group: GroupId,
        slot: u32,
        param: String,
    },
    /// A script variable (the script's control-changed callback sees the mapped value).
    /// Same name rules as [`Control::name`].
    Script { variable: String },
}

/// A parameter a binding (or a script) sets. `gain` is the linear volume route (a factor
/// on top of the target's own volume, 1 = unchanged); the others set the target's value in
/// its model unit: `volume` dB, `pan` -1..=1, `tune` semitones, `cutoff` Hz, `resonance` dB,
/// `attack` and `release` seconds (the amp envelope). M3b/T2 adds `fine` (cents), the rest
/// of the amp envelope (`delay`, `hold`, `decay` seconds, `sustain` 0..=1), the filter
/// envelope (`filter_delay` .. `filter_release`, `filter_sustain` 0..=1) and its depth
/// (`filter_env_depth`, cents).
///
/// Instruments take `gain`, `volume`, `pan`, `tune` and `fine` as their own settings; any
/// other parameter on an instrument target applies to every group. Zones take `gain`,
/// `volume`, `pan`, `tune` and `fine` only.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BindParam {
    Gain,
    Volume,
    Pan,
    Tune,
    Cutoff,
    Resonance,
    Attack,
    Release,
    Fine,
    Delay,
    Hold,
    Decay,
    Sustain,
    FilterDelay,
    FilterAttack,
    FilterHold,
    FilterDecay,
    FilterSustain,
    FilterRelease,
    FilterEnvDepth,
}

impl BindParam {
    /// True for the parameters a zone (and an instrument's own settings) has.
    pub fn is_voice_level(self) -> bool {
        matches!(
            self,
            BindParam::Gain
                | BindParam::Volume
                | BindParam::Pan
                | BindParam::Tune
                | BindParam::Fine
        )
    }
}

/// What an LFO binding moves.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LfoParam {
    /// Hz (0.01..=100).
    Rate,
    /// A factor on the depth of every route from the LFO (1 = as saved).
    Depth,
}

impl BindingTarget {
    /// The group a target names (group, LFO and effect targets).
    pub fn group(&self) -> Option<GroupId> {
        match self {
            BindingTarget::Group { group, .. }
            | BindingTarget::Lfo { group, .. }
            | BindingTarget::Effect { group, .. } => Some(*group),
            _ => None,
        }
    }

    /// [`BindingTarget::group`], mutable (for remapping ids).
    pub fn group_mut(&mut self) -> Option<&mut GroupId> {
        match self {
            BindingTarget::Group { group, .. }
            | BindingTarget::Lfo { group, .. }
            | BindingTarget::Effect { group, .. } => Some(group),
            _ => None,
        }
    }
}

/// The channel parameter id automation uses for a control: `ctl.<id>`
/// (`channel/<c>/param/ctl.<id>`).
pub fn control_param_id(id: ControlId) -> String {
    format!("ctl.{}", id.0)
}

/// The control a channel parameter id names (`ctl.<id>`), if any.
pub fn parse_control_param(param: &str) -> Option<ControlId> {
    param
        .strip_prefix("ctl.")
        .and_then(|n| n.parse().ok())
        .map(ControlId)
}

impl Control {
    /// A control with a range; value and default at `min`, no bindings (`id` is assigned by
    /// `Edit::add_control`).
    pub fn new(name: &str, kind: ControlKind, min: f32, max: f32) -> Self {
        Control {
            id: ControlId(0),
            name: name.into(),
            label: String::new(),
            kind,
            min,
            max,
            default: min,
            value: min,
            display: ControlDisplay::default(),
            bindings: Vec::new(),
            cc: None,
        }
    }

    /// The value scaled to 0..=1 over the control's range (0 when the range is empty).
    pub fn normalised(&self, value: f32) -> f32 {
        if self.max > self.min {
            ((value - self.min) / (self.max - self.min)).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The value at controller position `x` (0..=1), snapped for stepped kinds.
    pub fn from_normalised(&self, x: f32) -> f32 {
        self.snap(self.min + x.clamp(0.0, 1.0) * (self.max - self.min))
    }

    /// `v` clamped to the range and snapped to a step for menus, buttons, switches and
    /// stepped knobs.
    pub fn snap(&self, v: f32) -> f32 {
        let v = if v.is_finite() { v } else { self.default };
        let v = v.clamp(self.min, self.max.max(self.min));
        match self.kind {
            ControlKind::Menu | ControlKind::Button | ControlKind::Switch => v.round(),
            _ => match self.display.steps {
                Some(n) if n >= 2 && self.max > self.min => {
                    let step = (self.max - self.min) / (n - 1) as f32;
                    self.min + ((v - self.min) / step).round() * step
                }
                _ => v,
            },
        }
    }
}

impl ControlBinding {
    /// A linear binding from `from` to `to`.
    pub fn new(target: BindingTarget, from: f32, to: f32) -> Self {
        ControlBinding {
            target,
            from,
            to,
            curve: BindCurve::Linear,
            points: Vec::new(),
        }
    }

    /// The target value for control value `v` of `control`.
    pub fn map(&self, control: &Control, v: f32) -> f32 {
        self.map_normalised(control.normalised(v))
    }

    /// The target value at normalised control position `x` (0..=1). Real-time.
    pub fn map_normalised(&self, x: f32) -> f32 {
        let x = if x.is_finite() {
            x.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let [first, .., last] = self.points[..] {
            if x <= first[0] {
                return first[1];
            }
            if x >= last[0] {
                return last[1];
            }
            for w in self.points.windows(2) {
                let ([x0, y0], [x1, y1]) = (w[0], w[1]);
                if x <= x1 {
                    return if x1 > x0 {
                        y0 + (y1 - y0) * (x - x0) / (x1 - x0)
                    } else {
                        y1
                    };
                }
            }
            return last[1];
        }
        match self.curve {
            BindCurve::Linear => self.from + (self.to - self.from) * x,
            BindCurve::Exponential => {
                if self.from > 0.0 && self.to > 0.0 {
                    self.from * (self.to / self.from).powf(x)
                } else {
                    self.from + (self.to - self.from) * x
                }
            }
        }
    }
}

/// True for a name scripts, skins and agents may use: ASCII letters, digits and `_`, not
/// starting with a digit, 1..=64 bytes.
pub fn is_identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.as_bytes()[0].is_ascii_digit()
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

// ------------------------------------------------------------------------- scripts (M3b)

/// Longest script text accepted, bytes.
pub const MAX_SCRIPT_BYTES: usize = 1 << 20;

/// The language of an instrument's script.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScriptLanguage {
    /// Native scripts (DESIGN §8): sandboxed Luau.
    Luau,
    /// Kontakt Script Processor text, run by the clean-room KSP layer.
    Ksp,
}

impl ScriptLanguage {
    pub fn name(self) -> &'static str {
        match self {
            ScriptLanguage::Luau => "luau",
            ScriptLanguage::Ksp => "ksp",
        }
    }

    /// The script file name a new script of this language gets (`scripts/main.luau`).
    pub fn default_file(self) -> &'static str {
        match self {
            ScriptLanguage::Luau => "scripts/main.luau",
            ScriptLanguage::Ksp => "scripts/main.ksp",
        }
    }
}

/// An instrument's script (M3b contract 3/4): its language, where it is saved in the
/// instrument folder, and its text. One script per instrument.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct InstrumentScript {
    pub language: ScriptLanguage,
    /// The file it is saved as, relative to the instrument folder, under `scripts/`
    /// (`scripts/main.luau`).
    pub file: String,
    /// The script text (UTF-8, at most [`MAX_SCRIPT_BYTES`]).
    pub source: String,
    /// Values the script keeps across sessions (KSP `make_persistent`; the Luau equivalent),
    /// by variable name: numbers, strings, booleans, or arrays of them. They belong to the
    /// instrument, so they save with it (`[script.persistent]` in `instrument.toml`) and
    /// with the project; the host writes them back as an ordinary author-attributed patch of
    /// `instrument/<i>/script` (M3b/T3, T5), never from the audio thread.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub persistent: BTreeMap<String, serde_json::Value>,
}

impl InstrumentScript {
    pub fn new(language: ScriptLanguage, source: &str) -> Self {
        InstrumentScript {
            language,
            file: language.default_file().into(),
            source: source.into(),
            persistent: BTreeMap::new(),
        }
    }
}

/// The `extra` key importers keep KSP text under.
pub const KSP_SCRIPT_KEY: &str = "ksp.script";
/// The `extra` key an importer sets (to a short reason such as `encrypted`) instead of the
/// text when the script is protected. The text is never kept, decrypted or unlocked.
pub const KSP_PROTECTED_KEY: &str = "ksp.protected";
/// What the import note says about a protected script.
pub const PROTECTED_SCRIPT_NOTE: &str = "this script is protected; it does not run";

/// M3b contract 5: turns the KSP text an importer kept in `extra` into the instrument's
/// script, once, on import. Returns true when it changed the instrument.
///
/// - `ksp.script` (plain text) becomes an [`InstrumentScript`] in `ksp` saved as
///   `scripts/main.ksp`, and leaves `extra`; the importer's `kept` note for it is replaced
///   by a `kept` note saying the script is now the instrument's script.
/// - `ksp.protected` (a protected or encrypted script) becomes a `skipped` note,
///   [`PROTECTED_SCRIPT_NOTE`], and leaves `extra`. Nothing is run or unlocked.
/// - An instrument that already has a script keeps it; the kept text stays in `extra`.
pub fn ksp_script_from_extra(inst: &mut HausInstrument) -> bool {
    let mut changed = false;
    if let Some(reason) = inst.extra.remove(KSP_PROTECTED_KEY) {
        inst.import_notes.retain(|n| n.what != KSP_SCRIPT_KEY);
        inst.import_notes.push(ImportNote {
            kind: ImportNoteKind::Skipped,
            what: KSP_SCRIPT_KEY.into(),
            detail: if reason.trim().is_empty() {
                PROTECTED_SCRIPT_NOTE.into()
            } else {
                format!("{PROTECTED_SCRIPT_NOTE} ({})", reason.trim())
            },
            count: 1,
        });
        changed = true;
    }
    if inst.script.is_none()
        && let Some(text) = inst.extra.remove(KSP_SCRIPT_KEY)
    {
        inst.import_notes.retain(|n| n.what != KSP_SCRIPT_KEY);
        inst.import_notes.push(ImportNote {
            kind: ImportNoteKind::Kept,
            what: KSP_SCRIPT_KEY.into(),
            detail: "KSP script kept as the instrument's script (scripts/main.ksp); it runs in Beast's KSP layer, which logs and skips what it does not support".into(),
            count: 1,
        });
        inst.script = Some(InstrumentScript::new(ScriptLanguage::Ksp, &text));
        changed = true;
    }
    changed
}

// ------------------------------------------------------------------------- constructors

impl HausInstrument {
    /// An empty instrument (add groups and zones with the `Edit` helpers).
    pub fn new(name: &str) -> Self {
        Self {
            id: InstrumentId(0),
            name: name.into(),
            folder: None,
            settings: InstrumentSettings::default(),
            articulations: Vec::new(),
            modulation: Vec::new(),
            source: None,
            import_notes: Vec::new(),
            extra: BTreeMap::new(),
            ui: Vec::new(),
            ui_folder: None,
            skin: None,
            controls: BTreeMap::new(),
            script: None,
            groups: BTreeMap::new(),
            zones: BTreeMap::new(),
        }
    }

    /// The instrument's own patch value: everything but its groups, zones, controls and
    /// script (their own objects).
    pub fn header(&self) -> HausInstrument {
        let mut h = self.clone();
        h.groups.clear();
        h.zones.clear();
        h.controls.clear();
        h.script = None;
        h
    }

    pub fn group(&self, id: GroupId) -> ModelResult<&Group> {
        self.groups.get(&id).ok_or(ModelError::NoGroup(id))
    }

    pub fn zone(&self, id: ZoneId) -> ModelResult<&Zone> {
        self.zones.get(&id).ok_or(ModelError::NoZone(id))
    }

    pub fn control(&self, id: ControlId) -> ModelResult<&Control> {
        self.controls.get(&id).ok_or(ModelError::NoControl(id))
    }

    /// The control with this name, if any.
    pub fn control_named(&self, name: &str) -> Option<&Control> {
        self.controls.values().find(|c| c.name == name)
    }

    /// The controls with a binding to `group`.
    pub fn controls_binding_group(&self, group: GroupId) -> impl Iterator<Item = &Control> {
        self.controls
            .values()
            .filter(move |c| c.bindings.iter().any(|b| b.target.group() == Some(group)))
    }

    /// The controls with a binding to `zone`.
    pub fn controls_binding_zone(&self, zone: ZoneId) -> impl Iterator<Item = &Control> {
        self.controls.values().filter(move |c| {
            c.bindings
                .iter()
                .any(|b| matches!(b.target, BindingTarget::Zone { zone: z, .. } if z == zone))
        })
    }

    pub fn articulation(&self, id: ArticulationId) -> Option<&Articulation> {
        self.articulations.iter().find(|a| a.id == id)
    }

    /// The lowest articulation id not in use.
    pub fn next_articulation_id(&self) -> ArticulationId {
        let mut n = 0;
        while self.articulations.iter().any(|a| a.id.0 == n) {
            n += 1;
        }
        ArticulationId(n)
    }

    /// Zones in id order that belong to `group`.
    pub fn zones_of(&self, group: GroupId) -> impl Iterator<Item = &Zone> {
        self.zones.values().filter(move |z| z.group == group)
    }

    /// The highest output bus any group uses (0 = only the main output).
    pub fn max_output(&self) -> u32 {
        self.groups.values().map(|g| g.output).max().unwrap_or(0)
    }

    /// The asset reference a zone's sample resolves to (what `AssetResolver` takes): a
    /// registry entry's path, or the instrument folder joined with the zone's file path.
    /// `None` for a missing registry entry.
    pub fn sample_reference(&self, project: &Project, sample: &SampleRef) -> Option<String> {
        match sample {
            SampleRef::Registry(id) => project.samples.get(id).map(|e| e.path.clone()),
            SampleRef::File(path) => Some(match &self.folder {
                Some(dir) if !dir.is_empty() => {
                    format!("{}/{}", dir.trim_end_matches(['/', '\\']), path)
                }
                _ => path.clone(),
            }),
        }
    }
}

impl Group {
    /// A group with default settings (`id` is assigned by `Edit::add_group`).
    pub fn new(name: &str) -> Self {
        Self {
            id: GroupId(0),
            name: name.into(),
            color: 0,
            amp_env: Envelope::default(),
            filter_env: None,
            filter: None,
            lfos: Vec::new(),
            voice_limit: None,
            stealing: StealMode::default(),
            polyphony: Polyphony::default(),
            portamento: 0.0,
            round_robin: RoundRobinMode::default(),
            output: 0,
            effects: Vec::new(),
            articulations: Vec::new(),
            volume_db: 0.0,
            extra: BTreeMap::new(),
        }
    }
}

impl Zone {
    /// A zone over `keys` at full velocity range, with default settings (`id` is assigned by
    /// `Edit::add_zone`).
    pub fn new(group: GroupId, sample: SampleRef, keys: KeyRange, root_key: u8) -> Self {
        Self {
            id: ZoneId(0),
            group,
            sample,
            keys,
            velocity: VelRange::ALL,
            root_key,
            tune: 0,
            fine: 0.0,
            volume_db: 0.0,
            pan: 0.0,
            start: 0,
            end: None,
            looping: None,
            reverse: false,
            trigger: ZoneTrigger::Attack,
            one_shot: false,
            release_decay_db: 0.0,
            round_robin: None,
            cc_conditions: Vec::new(),
            crossfades: Vec::new(),
            cc_trigger: None,
        }
    }

    /// Plays `key` at MIDI velocity `vel`, ignoring controller conditions.
    pub fn maps(&self, key: u8, vel: u8) -> bool {
        self.keys.contains(key) && self.velocity.contains(vel)
    }
}

/// MIDI velocity (0..=127) for an engine velocity (0..=1): `round(v × 127)`.
pub fn midi_velocity(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 127.0).round() as u8
}

// ------------------------------------------------------------------------- validation

fn bad<T>(msg: String) -> ModelResult<T> {
    Err(ModelError::Invalid(msg))
}

fn check(name: &str, v: f32, lo: f32, hi: f32) -> ModelResult<()> {
    if v.is_finite() && (lo..=hi).contains(&v) {
        Ok(())
    } else {
        bad(format!("{name} {v} outside {lo}..{hi}"))
    }
}

fn check_key(name: &str, k: u8) -> ModelResult<()> {
    if k <= 127 {
        Ok(())
    } else {
        bad(format!("{name} {k} > 127"))
    }
}

fn check_range(name: &str, lo: u8, hi: u8) -> ModelResult<()> {
    check_key(name, lo)?;
    check_key(name, hi)?;
    if lo > hi {
        return bad(format!("{name} {lo}..{hi} is reversed"));
    }
    Ok(())
}

impl Envelope {
    pub fn validate(&self, name: &str) -> ModelResult<()> {
        for (n, v) in [
            ("delay", self.delay),
            ("attack", self.attack),
            ("hold", self.hold),
            ("decay", self.decay),
            ("release", self.release),
        ] {
            check(&format!("{name}.{n}"), v, 0.0, 60.0)?;
        }
        check(&format!("{name}.sustain"), self.sustain, 0.0, 1.0)
    }
}

/// Checks a zone on its own (the group and sample references are checked by the model).
pub fn validate_zone(z: &Zone) -> ModelResult<()> {
    check_range("keys", z.keys.lo, z.keys.hi)?;
    check_range("velocity", z.velocity.lo, z.velocity.hi)?;
    check_key("root_key", z.root_key)?;
    if !(-48..=48).contains(&z.tune) {
        return bad(format!("tune {} outside -48..48", z.tune));
    }
    check("fine", z.fine, -100.0, 100.0)?;
    check("volume_db", z.volume_db, -144.0, 24.0)?;
    check("pan", z.pan, -1.0, 1.0)?;
    check("release_decay_db", z.release_decay_db, 0.0, 200.0)?;
    if let SampleRef::File(p) = &z.sample
        && p.is_empty()
    {
        return bad("empty sample path".into());
    }
    if let Some(end) = z.end
        && end <= z.start
    {
        return bad(format!("end {end} is not after start {}", z.start));
    }
    if let Some(l) = &z.looping {
        if l.end <= l.start {
            return bad(format!(
                "loop end {} is not after loop start {}",
                l.end, l.start
            ));
        }
        if l.start < z.start || z.end.is_some_and(|e| l.end > e) {
            return bad("the loop lies outside the zone's start..end".into());
        }
        if l.crossfade > l.end - l.start {
            return bad("loop crossfade is longer than the loop".into());
        }
    }
    for c in &z.cc_conditions {
        check_key("cc controller", c.controller)?;
        check("cc lo", c.lo, 0.0, 1.0)?;
        check("cc hi", c.hi, 0.0, 1.0)?;
        if c.lo > c.hi {
            return bad("cc condition range is reversed".into());
        }
    }
    for x in &z.crossfades {
        if let CrossfadeSource::Cc { controller } = x.source {
            check_key("crossfade controller", controller)?;
        }
        for v in [x.in_lo, x.in_hi, x.out_lo, x.out_hi] {
            check("crossfade point", v, 0.0, 1.0)?;
        }
        if !(x.in_lo <= x.in_hi && x.in_hi <= x.out_lo && x.out_lo <= x.out_hi) {
            return bad("crossfade points must rise: in_lo <= in_hi <= out_lo <= out_hi".into());
        }
    }
    if let Some(t) = &z.cc_trigger {
        check_key("cc_trigger controller", t.controller)?;
        check("cc_trigger lo", t.lo, 0.0, 1.0)?;
        check("cc_trigger hi", t.hi, 0.0, 1.0)?;
        if t.lo > t.hi {
            return bad("cc_trigger range is reversed".into());
        }
    }
    Ok(())
}

/// Checks a control on its own (its binding targets and name uniqueness are checked by the
/// model).
pub fn validate_control(c: &Control) -> ModelResult<()> {
    if !is_identifier(&c.name) {
        return bad(format!(
            "control name {:?}: use letters, digits and _, not starting with a digit, at most 64",
            c.name
        ));
    }
    if c.label.len() > 256 {
        return bad("control label longer than 256 bytes".into());
    }
    for (n, v) in [
        ("min", c.min),
        ("max", c.max),
        ("default", c.default),
        ("value", c.value),
    ] {
        if !v.is_finite() {
            return bad(format!("control {n} is not a number"));
        }
    }
    if c.min > c.max {
        return bad(format!("control range {}..{} is reversed", c.min, c.max));
    }
    check("control default", c.default, c.min, c.max)?;
    check("control value", c.value, c.min, c.max)?;
    match c.kind {
        ControlKind::Menu => {
            let n = c.display.labels.len();
            if n == 0 {
                return bad("a menu needs at least one label".into());
            }
            if c.min != 0.0 || c.max != (n - 1) as f32 {
                return bad(format!("a menu with {n} labels runs 0..{}", n - 1));
            }
        }
        ControlKind::Button | ControlKind::Switch if c.min != 0.0 || c.max != 1.0 => {
            return bad("buttons and switches run 0..1".into());
        }
        ControlKind::Label if !c.bindings.is_empty() || c.cc.is_some() => {
            return bad("a label has no bindings or controller".into());
        }
        _ => {}
    }
    if matches!(c.display.steps, Some(n) if n < 2) {
        return bad("display steps must be at least 2".into());
    }
    if c.display.labels.iter().any(|l| l.len() > 256) {
        return bad("a menu label is longer than 256 bytes".into());
    }
    if c.bindings.len() > MAX_BINDINGS {
        return bad(format!(
            "{} bindings, at most {MAX_BINDINGS}",
            c.bindings.len()
        ));
    }
    for b in &c.bindings {
        validate_binding(b)?;
    }
    if let Some(cc) = c.cc {
        check_key("control cc", cc)?;
    }
    Ok(())
}

/// Checks one binding on its own (its group or zone is checked by the model).
pub fn validate_binding(b: &ControlBinding) -> ModelResult<()> {
    if !b.from.is_finite() || !b.to.is_finite() {
        return bad("binding range is not a number".into());
    }
    if b.curve == BindCurve::Exponential && !(b.from > 0.0 && b.to > 0.0) {
        return bad("an exponential binding runs between two values above 0".into());
    }
    if !b.points.is_empty() {
        if b.points.len() < 2 || b.points.len() > MAX_BINDING_POINTS {
            return bad(format!(
                "a binding table has 2..={MAX_BINDING_POINTS} points"
            ));
        }
        if b.points
            .iter()
            .any(|[x, y]| !x.is_finite() || !y.is_finite())
            || b.points.iter().any(|[x, _]| !(0.0..=1.0).contains(x))
            || b.points.windows(2).any(|w| w[1][0] < w[0][0])
        {
            return bad("binding table points are [x, value] with x rising over 0..1".into());
        }
    }
    match &b.target {
        BindingTarget::Script { variable } if !is_identifier(variable) => {
            return bad(format!("script variable {variable:?} is not a valid name"));
        }
        BindingTarget::Zone { param, .. } if !param.is_voice_level() => {
            return bad(format!(
                "a zone binding moves gain, volume, pan, tune or fine, not {param:?}"
            ));
        }
        BindingTarget::Lfo { lfo, .. } if *lfo >= 4 => {
            return bad(format!("lfo {lfo}: at most 4 per group"));
        }
        BindingTarget::Effect { param, .. } if param.is_empty() || param.len() > 64 => {
            return bad("an effect binding names the effect's parameter id".into());
        }
        _ => {}
    }
    Ok(())
}

/// Checks a script on its own: a file under `scripts/` (relative, forward slashes, no
/// `..`) and text within [`MAX_SCRIPT_BYTES`].
pub fn validate_script(s: &InstrumentScript) -> ModelResult<()> {
    let f = &s.file;
    let bad_path = !f.starts_with("scripts/")
        || f.contains('\\')
        || f.contains(':')
        || f.split('/').any(|c| c == ".." || c.is_empty());
    if bad_path {
        return bad(format!(
            "script file {f:?} must be a path under scripts/ in the instrument folder"
        ));
    }
    fn plain(v: &serde_json::Value, depth: u32) -> bool {
        match v {
            serde_json::Value::Null | serde_json::Value::Object(_) => false,
            serde_json::Value::Array(a) => depth == 0 && a.iter().all(|x| plain(x, 1)),
            _ => true,
        }
    }
    if let Some((k, _)) = s
        .persistent
        .iter()
        .find(|(k, v)| !is_identifier(k) || !plain(v, 0))
    {
        return bad(format!(
            "persistent value {k:?}: a valid name holding a number, string, boolean or a list of them"
        ));
    }
    if s.source.len() > MAX_SCRIPT_BYTES {
        return bad(format!(
            "script is {} bytes, at most {MAX_SCRIPT_BYTES}",
            s.source.len()
        ));
    }
    Ok(())
}

/// Checks a group on its own (articulation references are checked by the model).
pub fn validate_group(g: &Group) -> ModelResult<()> {
    g.amp_env.validate("amp_env")?;
    if let Some(e) = &g.filter_env {
        e.validate("filter_env")?;
    }
    if let Some(f) = &g.filter {
        check("filter.cutoff", f.cutoff, 10.0, 22_000.0)?;
        check("filter.resonance", f.resonance, 0.0, 40.0)?;
        check("filter.key_track", f.key_track, 0.0, 1200.0)?;
        check("filter.env_depth", f.env_depth, -9600.0, 9600.0)?;
    }
    if g.lfos.len() > 4 {
        return bad(format!("{} LFOs, at most 4", g.lfos.len()));
    }
    for l in &g.lfos {
        check("lfo.rate", l.rate, 0.01, 100.0)?;
        check("lfo.delay", l.delay, 0.0, 60.0)?;
        check("lfo.fade", l.fade, 0.0, 60.0)?;
    }
    if g.voice_limit == Some(0) {
        return bad("voice_limit must be at least 1".into());
    }
    check("portamento", g.portamento, 0.0, 10.0)?;
    check("volume_db", g.volume_db, -144.0, 24.0)?;
    if g.output >= MAX_OUTPUT_BUSES {
        return bad(format!("output {} >= {MAX_OUTPUT_BUSES}", g.output));
    }
    for e in &g.effects {
        if e.name.is_empty() {
            return bad("group effect without a name".into());
        }
        check("effect mix", e.mix, 0.0, 1.0)?;
    }
    let mut seen = std::collections::BTreeSet::new();
    if !g.articulations.iter().all(|a| seen.insert(*a)) {
        return bad("an articulation is listed twice".into());
    }
    Ok(())
}

/// Checks an instrument's own settings (not its groups and zones).
pub fn validate_instrument_header(i: &HausInstrument) -> ModelResult<()> {
    let s = &i.settings;
    check("volume_db", s.volume_db, -144.0, 24.0)?;
    check("pan", s.pan, -1.0, 1.0)?;
    if !(-48..=48).contains(&s.transpose) {
        return bad(format!("transpose {} outside -48..48", s.transpose));
    }
    check("tune_cents", s.tune_cents, -100.0, 100.0)?;
    if !(1..=1024).contains(&s.voice_limit) {
        return bad(format!("voice_limit {} outside 1..1024", s.voice_limit));
    }
    check("bend_up", s.bend_up, 0.0, 48.0)?;
    check("bend_down", s.bend_down, 0.0, 48.0)?;
    let mut seen = std::collections::BTreeSet::new();
    for c in &s.initial_cc {
        check_key("initial_cc controller", c.controller)?;
        check("initial_cc value", c.value, 0.0, 1.0)?;
        if !seen.insert(c.controller) {
            return bad(format!(
                "initial_cc lists controller {} twice",
                c.controller
            ));
        }
    }
    let mut ids = std::collections::BTreeSet::new();
    for a in &i.articulations {
        if !ids.insert(a.id) {
            return bad(format!("articulation {} twice", a.id));
        }
        match &a.trigger {
            ArticulationTrigger::Key { key } => check_key("keyswitch", *key)?,
            ArticulationTrigger::Cc { controller, lo, hi } => {
                check_key("articulation controller", *controller)?;
                check("articulation lo", *lo, 0.0, 1.0)?;
                check("articulation hi", *hi, 0.0, 1.0)?;
                if lo > hi {
                    return bad("articulation controller range is reversed".into());
                }
            }
        }
    }
    if let Some(d) = s.default_articulation
        && !ids.contains(&d)
    {
        return bad(format!("default articulation {d} does not exist"));
    }
    for r in &i.modulation {
        if !r.depth.is_finite() {
            return bad("modulation depth is not a number".into());
        }
        if let ModSource::Cc { controller } = r.source {
            check_key("modulation controller", controller)?;
        }
        if let ModSource::Lfo { index } = r.source
            && index >= 4
        {
            return bad(format!("lfo {index}: at most 4 per group"));
        }
        if let ModSource::Envelope { index } = r.source
            && index >= 2
        {
            return bad(format!("envelope {index}: 0 = amp, 1 = filter"));
        }
    }
    for f in &i.ui {
        if !skin_path_ok(f) {
            return bad(format!("ui file {f:?} must be a path under ui/"));
        }
    }
    if let Some(s) = &i.skin {
        validate_skin(s)?;
    }
    Ok(())
}

/// The modulation routes, groups and controls that refer to group/zone/articulation ids,
/// for the model's reference checks.
pub(crate) fn instrument_refs_ok(i: &HausInstrument) -> Result<(), String> {
    for r in &i.modulation {
        if let Some(g) = r.group
            && !i.groups.contains_key(&g)
        {
            return Err(format!("a modulation route names missing group {g}"));
        }
    }
    for g in i.groups.values() {
        for a in &g.articulations {
            if i.articulation(*a).is_none() {
                return Err(format!("group {} plays missing articulation {a}", g.id));
            }
        }
    }
    for c in i.controls.values() {
        control_refs_ok(i, c)?;
    }
    Ok(())
}

/// A control's references inside its instrument: binding groups and zones exist, the name is
/// not used by another control.
pub fn control_refs_ok(i: &HausInstrument, c: &Control) -> Result<(), String> {
    for b in &c.bindings {
        match &b.target {
            t if t.group().is_some_and(|g| !i.groups.contains_key(&g)) => {
                let group = t.group().expect("checked");
                return Err(format!("control {} binds missing group {group}", c.name));
            }
            BindingTarget::Zone { zone, .. } if !i.zones.contains_key(zone) => {
                return Err(format!("control {} binds missing zone {zone}", c.name));
            }
            _ => {}
        }
    }
    if let Some(o) = i
        .controls
        .values()
        .find(|o| o.id != c.id && o.name == c.name)
    {
        return Err(format!(
            "control name {:?} is already used by control {}",
            c.name, o.id
        ));
    }
    Ok(())
}

// ------------------------------------------------------------------------- project access

impl Project {
    pub fn instrument(&self, id: InstrumentId) -> ModelResult<&HausInstrument> {
        self.instruments
            .get(&id)
            .ok_or(ModelError::NoInstrument(id))
    }

    /// The channels that play an instrument.
    pub fn channels_playing(&self, id: InstrumentId) -> impl Iterator<Item = &Channel> {
        self.channels.values().filter(move |c| {
            matches!(c.instrument, InstrumentSpec::MultiSampler { instrument: Some(i), .. } if i == id)
        })
    }
}
