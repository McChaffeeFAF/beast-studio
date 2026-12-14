//! Script-facing events and actions (M3b contract 1 and 3).
//!
//! # Units
//!
//! | quantity | unit |
//! |---|---|
//! | time | [`SampleTime`]: frames since the instance's last reset, engine sample rate |
//! | key | MIDI key 0..=127 (60 = C4) |
//! | velocity | 0.0..=1.0 (MIDI velocity / 127) |
//! | tune | semitones (fractional) |
//! | volume | decibels (0 = unchanged) |
//! | pan | -1.0 (left) ..= 1.0 (right) |
//! | controller value | 0.0..=1.0; pitch bend -1.0..=1.0 |
//! | control value | the control's own range (`ph_core::Control::min..=max`) |
//!
//! Engines present their own units to script authors (KSP uses millicents and 1..=127 for
//! velocity); they convert at the boundary.

/// Frames since the instrument instance's last reset (transport stop, seek, play start, a
/// rebuild), at the engine's sample rate.
pub type SampleTime = u64;

/// Id of a note event. Notes from the song or a keyboard carry the engine's id (below
/// [`SCRIPT_NOTE_BIT`]); notes a script plays get ids with that bit set, so the two never
/// collide (voices are released by id).
pub type NoteId = u32;

/// Set in the id of every note a script starts ([`ScriptAction::NoteOn`]).
pub const SCRIPT_NOTE_BIT: u32 = 0x8000_0000;

/// Controller number of pitch bend in [`ScriptEvent::Controller`] (value -1..=1).
pub const CONTROLLER_PITCH_BEND: u8 = 128;
/// Controller number of channel pressure in [`ScriptEvent::Controller`].
pub const CONTROLLER_PRESSURE: u8 = 129;

/// What a callback is called for. `Copy`: it crosses to the script thread through a
/// preallocated queue.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ScriptEvent {
    /// A note starts (the **note** callback). Unless the script ignores it, the note plays,
    /// with any tune, volume or pan changes the callback made to it.
    NoteOn {
        id: NoteId,
        key: u8,
        velocity: f32,
        /// The note's own pan and tuning (semitones) as sequenced.
        pan: f32,
        tune: f32,
    },
    /// A note is let go (the **release** callback). Unless the script ignores it, the note
    /// and the child notes it started without a duration are released.
    NoteOff { id: NoteId, key: u8, velocity: f32 },
    /// A controller moved (the **controller** callback): 0..=127 are MIDI CCs,
    /// [`CONTROLLER_PITCH_BEND`] and [`CONTROLLER_PRESSURE`] the others. Observed only: the
    /// sampler applies controllers itself.
    Controller { controller: u8, value: f32 },
    /// An instrument control changed (the **control changed** callback). `control` is the
    /// control's model id (`ph_core::ControlId`).
    Control { control: u32, value: f32 },
    /// A timer the script set ([`crate::Ctx::set_timer`]) is due (the **timer** callback).
    Timer { token: u64 },
}

impl ScriptEvent {
    /// The callback this event runs.
    pub fn callback(&self) -> Callback {
        match self {
            ScriptEvent::NoteOn { .. } => Callback::Note,
            ScriptEvent::NoteOff { .. } => Callback::Release,
            ScriptEvent::Controller { .. } => Callback::Controller,
            ScriptEvent::Control { .. } => Callback::Control,
            ScriptEvent::Timer { .. } => Callback::Timer,
        }
    }
}

/// The callbacks a script may define.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Callback {
    /// Once, when the instance is created (declare controls, set variables).
    Init,
    Note,
    Release,
    Controller,
    Control,
    Timer,
}

impl Callback {
    pub fn name(self) -> &'static str {
        match self {
            Callback::Init => "init",
            Callback::Note => "note",
            Callback::Release => "release",
            Callback::Controller => "controller",
            Callback::Control => "control",
            Callback::Timer => "timer",
        }
    }
}

/// An event with its time.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Stamped<T> {
    pub time: SampleTime,
    pub item: T,
}

/// A parameter a script (or a control binding) may set on a group or zone. Units as the
/// model: `Gain` is a linear factor applied on top of the group's own volume (1 = as is),
/// `Volume` decibels, `Pan` -1..=1, `Tune` semitones, `Cutoff` Hz, `Resonance` dB, `Attack`
/// and `Release` seconds.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum EngineParam {
    Gain,
    Volume,
    Pan,
    Tune,
    Cutoff,
    Resonance,
    Attack,
    Release,
}

/// What a script makes happen. `Copy`, stamped in sample time: it crosses to the audio
/// thread through a preallocated queue. Logging is an action too, but log lines never
/// reach the audio thread: they go to [`LogLine`]s on the control side.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum ScriptAction {
    /// Start a note. For a note the script let through, `id` is the incoming note's id; for
    /// a note the script played, an id with [`SCRIPT_NOTE_BIT`].
    NoteOn {
        id: NoteId,
        key: u8,
        velocity: f32,
        /// Semitones (the note's own tuning plus changes).
        tune: f32,
        /// Decibels.
        volume: f32,
        pan: f32,
    },
    /// Release a note (and its voices).
    NoteOff {
        id: NoteId,
        key: u8,
        velocity: f32,
    },
    /// Change a sounding note's tuning (semitones), volume (dB) or pan: absolute, or added
    /// to the current value when `relative`.
    Tune {
        id: NoteId,
        semitones: f32,
        relative: bool,
    },
    Volume {
        id: NoteId,
        db: f32,
        relative: bool,
    },
    Pan {
        id: NoteId,
        pan: f32,
        relative: bool,
    },
    /// Set a group parameter (`group` is the model's `GroupId`).
    GroupParam {
        group: u32,
        param: EngineParam,
        value: f32,
    },
    /// Set a zone parameter (`zone` is the model's `ZoneId`).
    ZoneParam {
        zone: u32,
        param: EngineParam,
        value: f32,
    },
    /// Move an instrument control (`control` is the model's `ControlId`) to `value`.
    Control {
        control: u32,
        value: f32,
    },
}

/// How serious a log line is.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    /// `log()` / `message()` from the script.
    Info,
    /// Something the host changed: an unsupported built-in was skipped, ...
    Warning,
    /// A compile or run-time error, a budget overrun, the memory cap.
    Error,
}

impl LogLevel {
    pub fn name(self) -> &'static str {
        match self {
            LogLevel::Info => "info",
            LogLevel::Warning => "warning",
            LogLevel::Error => "error",
        }
    }
}

/// One line of a script's log (`sampler.script_log`).
#[derive(Clone, Debug, PartialEq)]
pub struct LogLine {
    /// When it happened, in the instance's sample time (0 for compile errors).
    pub time: SampleTime,
    pub level: LogLevel,
    /// The script line it concerns (1-based), when the engine knows it.
    pub line: Option<u32>,
    pub message: String,
}
