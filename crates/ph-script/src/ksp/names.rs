//! Built-in names: the supported commands with their signatures, the built-in variables and
//! constants, and the rules for unsupported names (ksp.md Parts 2-6, `docs/parity/ksp.md`).
//! Constant values are Beast decisions (ksp.md §2.4): scripts that depend on them are not
//! supported.

use super::Ty;

/// The supported commands and functions.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Fn {
    Message,
    Inc,
    Dec,
    Abs,
    Signbit,
    Sgn,
    ShLeft,
    ShRight,
    Random,
    Msb,
    Lsb,
    Exp,
    Exp2,
    Log,
    Log2,
    Log10,
    Pow,
    Sqrt,
    Cbrt,
    Ceil,
    Floor,
    Round,
    Cos,
    Sin,
    Tan,
    Acos,
    Asin,
    Atan,
    Real,
    Int,
    IntToReal,
    RealToInt,
    InRange,
    PlayNote,
    IgnoreEvent,
    NoteOff,
    ChangeTune,
    ChangeVol,
    ChangePan,
    ChangeVelo,
    ChangeNote,
    SetEventPar,
    GetEventPar,
    SetEventMark,
    DeleteEventMark,
    ByMarks,
    AllowGroup,
    DisallowGroup,
    GetGroupIdx,
    FindGroup,
    Wait,
    ResetKspTimer,
    AddMenuItem,
    GetUiId,
    SetControlPar,
    SetControlParStr,
    GetControlPar,
    GetControlParStr,
    SetKnobDefval,
    SetKnobLabel,
    SetKnobUnit,
    SetText,
    MakePersistent,
    MakeInstrPersistent,
    ReadPersistentVar,
    SetEnginePar,
    GetEnginePar,
    GetModIdx,
}

/// How an argument is taken.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum A {
    /// An integer expression.
    I,
    /// A real expression.
    R,
    /// An integer or a real (every `N` of one call the same type).
    N,
    /// A string expression.
    S,
    /// Any value (integer, real or string).
    Any,
    /// A variable itself (not its value).
    Var,
    /// A widget variable.
    Widget,
    /// An integer variable or cell to change (`inc`, `dec`).
    LInt,
}

/// What a command returns.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Ret {
    Void,
    T(Ty),
    /// The type of its `N` arguments.
    SameN,
}

/// Where a command may be used (ksp.md §2.3).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Allowed {
    Anywhere,
    InitOnly,
    NoteRelease,
    NoteOnly,
}

pub struct Sig {
    pub name: &'static str,
    pub f: Fn,
    pub args: &'static [A],
    /// Arguments that may be left out at the end.
    pub optional: usize,
    pub ret: Ret,
    pub allowed: Allowed,
}

use A::*;
use Allowed::*;
use Ret::*;

const fn sig(name: &'static str, f: Fn, args: &'static [A], ret: Ret) -> Sig {
    Sig {
        name,
        f,
        args,
        optional: 0,
        ret,
        allowed: Anywhere,
    }
}

const fn only(mut s: Sig, a: Allowed) -> Sig {
    s.allowed = a;
    s
}

const fn opt(mut s: Sig, n: usize) -> Sig {
    s.optional = n;
    s
}

const INT: Ret = T(Ty::Int);
const REAL: Ret = T(Ty::Real);
const STR: Ret = T(Ty::Str);
const BOOL: Ret = T(Ty::Bool);

pub const SIGS: &[Sig] = &[
    sig("message", Fn::Message, &[Any], Void),
    sig("inc", Fn::Inc, &[LInt], Void),
    sig("dec", Fn::Dec, &[LInt], Void),
    sig("abs", Fn::Abs, &[N], SameN),
    sig("signbit", Fn::Signbit, &[N], INT),
    sig("sgn", Fn::Sgn, &[N], INT),
    sig("sh_left", Fn::ShLeft, &[I, I], INT),
    sig("sh_right", Fn::ShRight, &[I, I], INT),
    sig("random", Fn::Random, &[I, I], INT),
    sig("msb", Fn::Msb, &[I], INT),
    sig("lsb", Fn::Lsb, &[I], INT),
    sig("exp", Fn::Exp, &[R], REAL),
    sig("exp2", Fn::Exp2, &[R], REAL),
    sig("log", Fn::Log, &[R], REAL),
    sig("log2", Fn::Log2, &[R], REAL),
    sig("log10", Fn::Log10, &[R], REAL),
    sig("pow", Fn::Pow, &[R, R], REAL),
    sig("sqrt", Fn::Sqrt, &[R], REAL),
    sig("cbrt", Fn::Cbrt, &[R], REAL),
    sig("ceil", Fn::Ceil, &[R], REAL),
    sig("floor", Fn::Floor, &[R], REAL),
    sig("round", Fn::Round, &[R], REAL),
    sig("cos", Fn::Cos, &[R], REAL),
    sig("sin", Fn::Sin, &[R], REAL),
    sig("tan", Fn::Tan, &[R], REAL),
    sig("acos", Fn::Acos, &[R], REAL),
    sig("asin", Fn::Asin, &[R], REAL),
    sig("atan", Fn::Atan, &[R], REAL),
    sig("real", Fn::Real, &[I], REAL),
    sig("int", Fn::Int, &[R], INT),
    sig("int_to_real", Fn::IntToReal, &[I], REAL),
    sig("real_to_int", Fn::RealToInt, &[R], INT),
    sig("in_range", Fn::InRange, &[N, N, N], BOOL),
    sig("play_note", Fn::PlayNote, &[I, I, I, I], INT),
    only(
        sig("ignore_event", Fn::IgnoreEvent, &[I], Void),
        NoteRelease,
    ),
    opt(sig("note_off", Fn::NoteOff, &[I, I], Void), 1),
    sig("change_tune", Fn::ChangeTune, &[I, I, I], Void),
    sig("change_vol", Fn::ChangeVol, &[I, I, I], Void),
    sig("change_pan", Fn::ChangePan, &[I, I, I], Void),
    only(sig("change_velo", Fn::ChangeVelo, &[I, I], Void), NoteOnly),
    only(sig("change_note", Fn::ChangeNote, &[I, I], Void), NoteOnly),
    sig("set_event_par", Fn::SetEventPar, &[I, I, I], Void),
    sig("get_event_par", Fn::GetEventPar, &[I, I], INT),
    sig("set_event_mark", Fn::SetEventMark, &[I, I], Void),
    sig("delete_event_mark", Fn::DeleteEventMark, &[I, I], Void),
    sig("by_marks", Fn::ByMarks, &[I], INT),
    only(sig("allow_group", Fn::AllowGroup, &[I], Void), NoteRelease),
    only(
        sig("disallow_group", Fn::DisallowGroup, &[I], Void),
        NoteRelease,
    ),
    sig("get_group_idx", Fn::GetGroupIdx, &[S], INT),
    sig("find_group", Fn::FindGroup, &[S], INT),
    sig("wait", Fn::Wait, &[I], Void),
    sig("reset_ksp_timer", Fn::ResetKspTimer, &[], Void),
    only(
        sig("add_menu_item", Fn::AddMenuItem, &[Widget, S, I], Void),
        InitOnly,
    ),
    sig("get_ui_id", Fn::GetUiId, &[Var], INT),
    sig("set_control_par", Fn::SetControlPar, &[I, I, I], Void),
    sig(
        "set_control_par_str",
        Fn::SetControlParStr,
        &[I, I, S],
        Void,
    ),
    sig("get_control_par", Fn::GetControlPar, &[I, I], INT),
    sig("get_control_par_str", Fn::GetControlParStr, &[I, I], STR),
    sig("set_knob_defval", Fn::SetKnobDefval, &[Widget, I], Void),
    sig("set_knob_label", Fn::SetKnobLabel, &[Widget, S], Void),
    sig("set_knob_unit", Fn::SetKnobUnit, &[Widget, I], Void),
    sig("set_text", Fn::SetText, &[Widget, S], Void),
    sig("make_persistent", Fn::MakePersistent, &[Var], Void),
    sig(
        "make_instr_persistent",
        Fn::MakeInstrPersistent,
        &[Var],
        Void,
    ),
    only(
        sig("read_persistent_var", Fn::ReadPersistentVar, &[Var], Void),
        InitOnly,
    ),
    sig("set_engine_par", Fn::SetEnginePar, &[I, I, I, I, I], Void),
    sig("get_engine_par", Fn::GetEnginePar, &[I, I, I, I], INT),
    sig("get_mod_idx", Fn::GetModIdx, &[I, S], INT),
];

pub fn sig_of(name: &str) -> Option<&'static Sig> {
    SIGS.iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

/// The supported callbacks.
pub const CALLBACKS: &[&str] = &[
    "init",
    "note",
    "release",
    "controller",
    "ui_control",
    "ui_controls",
    "persistence_changed",
];

/// The six subset widgets.
pub const WIDGETS: &[&str] = &["knob", "slider", "menu", "button", "switch", "label"];

/// Widgets that compile as plain variables and are logged (ksp.md Part 6).
pub const UNSUPPORTED_WIDGETS: &[&str] = &[
    "table",
    "xy",
    "waveform",
    "wavetable",
    "value_edit",
    "text_edit",
    "level_meter",
    "file_selector",
    "mouse_area",
    "panel",
];

/// Built-in variables read at run time.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BVar {
    EventId,
    EventNote,
    EventVelocity,
    CcNum,
    NoteHeld,
    EngineUptime,
    KspTimer,
    CallbackId,
    UiId,
    NumGroups,
}

/// Built-in arrays.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BArr {
    Cc,
    CcTouched,
    KeyDown,
    NoteDuration,
    EventPar,
}

impl BArr {
    /// The number of cells.
    pub fn cells(self) -> usize {
        match self {
            BArr::Cc | BArr::CcTouched => 130,
            BArr::KeyDown | BArr::NoteDuration => 128,
            BArr::EventPar => 4,
        }
    }
}

pub fn builtin_var(prefix: char, name: &str) -> Option<BVar> {
    if prefix != '$' {
        return None;
    }
    Some(match name.to_ascii_uppercase().as_str() {
        "EVENT_ID" => BVar::EventId,
        "EVENT_NOTE" => BVar::EventNote,
        "EVENT_VELOCITY" => BVar::EventVelocity,
        "CC_NUM" => BVar::CcNum,
        "NOTE_HELD" => BVar::NoteHeld,
        "ENGINE_UPTIME" => BVar::EngineUptime,
        "KSP_TIMER" => BVar::KspTimer,
        "NI_CALLBACK_ID" => BVar::CallbackId,
        "NI_UI_ID" => BVar::UiId,
        "NUM_GROUPS" => BVar::NumGroups,
        _ => return None,
    })
}

pub fn builtin_array(prefix: char, name: &str) -> Option<BArr> {
    if prefix != '%' {
        return None;
    }
    Some(match name.to_ascii_uppercase().as_str() {
        "CC" => BArr::Cc,
        "CC_TOUCHED" => BArr::CcTouched,
        "KEY_DOWN" => BArr::KeyDown,
        "NOTE_DURATION" => BArr::NoteDuration,
        "EVENT_PAR" => BArr::EventPar,
        _ => return None,
    })
}

// ---- constant values (Beast decisions, ksp.md §2.4)

pub const NI_NOT_FOUND: i32 = -1;
pub const ALL_EVENTS: i32 = -2;
pub const ALL_GROUPS: i32 = -3;
/// `by_marks(mask)` is `BY_MARKS | mask` (masks have at most 28 bits).
pub const BY_MARKS: i32 = i32::MIN;
pub const MARK_BITS: i32 = (1 << 28) - 1;
/// Unsupported reserved-prefix constants are `UNSUPPORTED_BASE + n` (n into the program's
/// list of their names), so none equals a supported one.
pub const UNSUPPORTED_BASE: i32 = 0xA000_0000u32 as i32;
pub const UNSUPPORTED_MAX: i32 = 0xA0FF_FFFFu32 as i32;
pub const FIRST_UI_ID: i32 = 32768;

pub mod ev {
    pub const PAR_0: i32 = 0;
    pub const VOLUME: i32 = 100;
    pub const PAN: i32 = 101;
    pub const TUNE: i32 = 102;
    pub const NOTE: i32 = 103;
    pub const VELOCITY: i32 = 104;
    pub const REL_VELOCITY: i32 = 105;
    pub const MIDI_CHANNEL: i32 = 106;
    pub const SOURCE: i32 = 107;
    pub const PLAY_POS: i32 = 108;
    pub const ZONE_ID: i32 = 109;
}

pub mod cp {
    pub const NONE: i32 = 1000;
    pub const VALUE: i32 = 1001;
    pub const DEFAULT_VALUE: i32 = 1002;
    pub const MIN_VALUE: i32 = 1003;
    pub const MAX_VALUE: i32 = 1004;
    pub const LABEL: i32 = 1005;
    pub const TEXT: i32 = 1006;
    pub const UNIT: i32 = 1007;
    pub const HELP: i32 = 1008;
    pub const SHORT_NAME: i32 = 1009;
    pub const IDENTIFIER: i32 = 1010;
    pub const AUTOMATION_NAME: i32 = 1011;
    pub const ALLOW_AUTOMATION: i32 = 1012;
    pub const AUTOMATION_ID: i32 = 1013;
    pub const CUSTOM_ID: i32 = 1014;
    pub const TYPE: i32 = 1015;
    pub const HIDE: i32 = 1016;
    pub const POS_X: i32 = 1017;
    pub const POS_Y: i32 = 1018;
    pub const WIDTH: i32 = 1019;
    pub const HEIGHT: i32 = 1020;
    pub const NUM_ITEMS: i32 = 1021;
    pub const SELECTED_ITEM_IDX: i32 = 1022;
}

pub mod ep {
    pub const VOLUME: i32 = 2001;
    pub const PAN: i32 = 2002;
    pub const TUNE: i32 = 2003;
    pub const CUTOFF: i32 = 2004;
    pub const RESONANCE: i32 = 2005;
    pub const ATTACK: i32 = 2006;
    pub const RELEASE: i32 = 2007;
}

/// A built-in constant's value (`$NAME` or `~NAME`).
pub enum Const {
    Int(i32),
    Real(f64),
}

pub fn constant(prefix: char, name: &str) -> Option<Const> {
    let n = name.to_ascii_uppercase();
    if prefix == '~' {
        return match n.as_str() {
            "NI_MATH_PI" => Some(Const::Real(std::f64::consts::PI)),
            "NI_MATH_E" => Some(Const::Real(std::f64::consts::E)),
            _ => None,
        };
    }
    if prefix != '$' {
        return None;
    }
    if let Some(k) = n.strip_prefix("MARK_")
        && let Ok(k) = k.parse::<u32>()
        && (1..=28).contains(&k)
    {
        return Some(Const::Int(1 << (k - 1)));
    }
    if let Some(k) = n.strip_prefix("EVENT_PAR_")
        && let Ok(k) = k.parse::<i32>()
        && (0..=3).contains(&k)
    {
        return Some(Const::Int(ev::PAR_0 + k));
    }
    Some(Const::Int(match n.as_str() {
        "NI_NOT_FOUND" => NI_NOT_FOUND,
        "ALL_EVENTS" => ALL_EVENTS,
        "ALL_GROUPS" => ALL_GROUPS,
        "VCC_PITCH_BEND" => 128,
        "VCC_MONO_AT" => 129,
        "CURRENT_SCRIPT_SLOT" => 0,
        "EVENT_PAR_VOLUME" => ev::VOLUME,
        "EVENT_PAR_PAN" => ev::PAN,
        "EVENT_PAR_TUNE" => ev::TUNE,
        "EVENT_PAR_NOTE" => ev::NOTE,
        "EVENT_PAR_VELOCITY" => ev::VELOCITY,
        "EVENT_PAR_REL_VELOCITY" => ev::REL_VELOCITY,
        "EVENT_PAR_MIDI_CHANNEL" => ev::MIDI_CHANNEL,
        "EVENT_PAR_SOURCE" => ev::SOURCE,
        "EVENT_PAR_PLAY_POS" => ev::PLAY_POS,
        "EVENT_PAR_ZONE_ID" => ev::ZONE_ID,
        "CONTROL_PAR_NONE" => cp::NONE,
        "CONTROL_PAR_VALUE" => cp::VALUE,
        "CONTROL_PAR_DEFAULT_VALUE" => cp::DEFAULT_VALUE,
        "CONTROL_PAR_MIN_VALUE" => cp::MIN_VALUE,
        "CONTROL_PAR_MAX_VALUE" => cp::MAX_VALUE,
        "CONTROL_PAR_LABEL" => cp::LABEL,
        "CONTROL_PAR_TEXT" => cp::TEXT,
        "CONTROL_PAR_UNIT" => cp::UNIT,
        "CONTROL_PAR_HELP" => cp::HELP,
        "CONTROL_PAR_SHORT_NAME" => cp::SHORT_NAME,
        "CONTROL_PAR_IDENTIFIER" => cp::IDENTIFIER,
        "CONTROL_PAR_AUTOMATION_NAME" => cp::AUTOMATION_NAME,
        "CONTROL_PAR_ALLOW_AUTOMATION" => cp::ALLOW_AUTOMATION,
        "CONTROL_PAR_AUTOMATION_ID" => cp::AUTOMATION_ID,
        "CONTROL_PAR_CUSTOM_ID" => cp::CUSTOM_ID,
        "CONTROL_PAR_TYPE" => cp::TYPE,
        "CONTROL_PAR_HIDE" => cp::HIDE,
        "CONTROL_PAR_POS_X" => cp::POS_X,
        "CONTROL_PAR_POS_Y" => cp::POS_Y,
        "CONTROL_PAR_WIDTH" => cp::WIDTH,
        "CONTROL_PAR_HEIGHT" => cp::HEIGHT,
        "CONTROL_PAR_NUM_ITEMS" => cp::NUM_ITEMS,
        "CONTROL_PAR_SELECTED_ITEM_IDX" => cp::SELECTED_ITEM_IDX,
        "HIDE_PART_BG" => 1,
        "HIDE_PART_VALUE" => 2,
        "ENGINE_PAR_VOLUME" => ep::VOLUME,
        "ENGINE_PAR_PAN" => ep::PAN,
        "ENGINE_PAR_TUNE" => ep::TUNE,
        "ENGINE_PAR_CUTOFF" => ep::CUTOFF,
        "ENGINE_PAR_RESONANCE" => ep::RESONANCE,
        "ENGINE_PAR_ATTACK" => ep::ATTACK,
        "ENGINE_PAR_RELEASE" => ep::RELEASE,
        "KNOB_UNIT_NONE" => 0,
        "KNOB_UNIT_DB" => 1,
        "KNOB_UNIT_HZ" => 2,
        "KNOB_UNIT_PERCENT" => 3,
        "KNOB_UNIT_MS" => 4,
        "KNOB_UNIT_ST" => 5,
        "KNOB_UNIT_OCT" => 6,
        // $NI_CONTROL_TYPE_KNOB is documented; the other five follow its pattern (Beast)
        "NI_CONTROL_TYPE_KNOB" => 1,
        "NI_CONTROL_TYPE_SLIDER" => 2,
        "NI_CONTROL_TYPE_MENU" => 3,
        "NI_CONTROL_TYPE_BUTTON" => 4,
        "NI_CONTROL_TYPE_SWITCH" => 5,
        "NI_CONTROL_TYPE_LABEL" => 6,
        _ => return None,
    }))
}

/// Reserved prefixes (ksp.md §1.1): an undeclared name starting with one is an unsupported
/// built-in constant (logged when used), never a compile error.
pub const RESERVED_PREFIXES: &[&str] = &[
    "NI_",
    "CONTROL_PAR_",
    "EVENT_PAR_",
    "ENGINE_PAR_",
    "ZONE_PAR_",
    "LOOP_PAR_",
];

/// Built-in variables and constants of [K8] that are not supported (from the parity table:
/// `unsupported` and `proposed (no spec yet)` rows, and proposed rows whose semantics need
/// what the host does not have, such as the tempo). Names ending in `_` are families.
pub const UNSUPPORTED_VARS: &[&str] = &[
    "$VNC_PITCH_BEND",
    "$EVENT_STATUS_",
    "%GROUPS_AFFECTED",
    "%KEY_DOWN_OCT",
    "%POLY_AT",
    "$POLY_AT_NUM",
    "$RPN_ADDRESS",
    "$RPN_VALUE",
    "$CURRENT_EVENT",
    "%GROUPS_SELECTED",
    "$REF_GROUP_IDX",
    "$NUM_ZONES",
    "$NUM_OUTPUT_CHANNELS",
    "$PLAYED_VOICES_INST",
    "$PLAYED_VOICES_TOTAL",
    "$GET_FOLDER_",
    "$DISTANCE_BAR_START",
    "$DURATION_",
    "$SIGNATURE_NUM",
    "$SIGNATURE_DENOM",
    "$INST_ICON_ID",
    "$INST_WALLPAPER_ID",
    "$MIDI_CHANNEL",
    "$MIDI_COMMAND",
    "$MIDI_BYTE_1",
    "$MIDI_BYTE_2",
    "$MIDI_COMMAND_",
    "$HIDE_",
    "$KNOB_UNIT_",
];

/// True when `prefix name` is an unsupported built-in (listed or by reserved prefix).
pub fn unsupported_var(prefix: char, name: &str) -> bool {
    let up = name.to_ascii_uppercase();
    let full = format!("{prefix}{up}");
    UNSUPPORTED_VARS.iter().any(|u| {
        if u.ends_with('_') {
            full.starts_with(u)
        } else {
            full == *u
        }
    }) || (matches!(prefix, '$' | '~') && RESERVED_PREFIXES.iter().any(|p| up.starts_with(p)))
}
