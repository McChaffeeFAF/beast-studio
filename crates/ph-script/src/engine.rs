//! The interface script engines implement ([`ScriptEngine`]) and the context they act
//! through ([`Ctx`]). Luau (M3b/T3) and compiled KSP (M3b/T5) implement it; so does the
//! Rust test engine in [`crate::testing`].

use crate::types::*;
use std::collections::HashMap;
use std::sync::Arc;

/// Limits for one script instance. **Provisional until the Luau work (M3b/T3)** measures
/// real scripts: the numbers may change, the rules do not.
///
/// The two limits work together. The interrupt budget bounds how long a callback runs, but
/// one interrupt point can do a lot of work (a 64 MB `string.rep` is a single point); the
/// memory cap bounds that.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Budget {
    /// **Interrupt points** one callback may pass, counted by the engine through
    /// [`Ctx::charge`]. For Luau these are the interrupt hook's firings: calls, returns, loop
    /// back-edges and string pattern-matching steps, not single instructions; the count is
    /// deterministic only with the Luau compiler optimisation level pinned (M3b/T1 used
    /// level 1) and may change with a Luau upgrade (a golden re-render then shows it). For
    /// the KSP layer, one point per statement or loop iteration of its interpreter. Never
    /// wall time. Running out must not be catchable by the script (`pcall` in Luau).
    pub interrupts: u64,
    /// Memory the instance may hold, bytes ([`ScriptEngine::memory_used`]). Going over stops
    /// the script for good (the instrument plays unscripted) and is logged.
    pub memory_bytes: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            interrupts: 1_000_000,
            memory_bytes: 16 << 20,
        }
    }
}

/// The current callback ran out of interrupt points. The engine must stop the callback when
/// [`Ctx::charge`] returns this (and return `Err(ScriptError::overrun())`); the host drops
/// whatever the callback did either way.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Overrun;

/// Why a callback (or the compile) failed.
#[derive(Clone, Debug, PartialEq)]
pub struct ScriptError {
    /// 1-based script line, when known.
    pub line: Option<u32>,
    pub message: String,
    /// True when the callback stopped because its budget ran out.
    pub overrun: bool,
}

impl ScriptError {
    pub fn new(line: Option<u32>, message: impl Into<String>) -> Self {
        ScriptError {
            line,
            message: message.into(),
            overrun: false,
        }
    }

    pub fn overrun() -> Self {
        ScriptError {
            line: None,
            message: "budget exceeded".into(),
            overrun: true,
        }
    }
}

impl From<Overrun> for ScriptError {
    fn from(_: Overrun) -> Self {
        ScriptError::overrun()
    }
}

/// A script engine: one compiled script for one instrument instance. Runs on the script
/// thread (never the audio thread), so it may allocate; it must be deterministic: the same
/// calls in the same order give the same actions, whatever the wall clock says.
///
/// Not `Send`: a Luau state cannot move between threads. Engines are **made on the script
/// thread** by a [`ScriptFactory`] (which is `Send`) and live there until dropped.
pub trait ScriptEngine {
    /// `luau`, `ksp`, or `test` for test engines.
    fn language(&self) -> &str;

    /// The **init** callback, once, before any event.
    fn init(&mut self, ctx: &mut Ctx<'_>) -> Result<(), ScriptError>;

    /// The note, release, controller, control or timer callback for `event`.
    fn on_event(&mut self, event: &ScriptEvent, ctx: &mut Ctx<'_>) -> Result<(), ScriptError>;

    /// The transport was reset (stop, seek, play start): suspended callbacks are abandoned
    /// (their timers are dropped by the host). Script variables may stay.
    fn reset(&mut self) {}

    /// True when [`ScriptEngine::reset`] makes the engine new (its variables gone) and the
    /// host must run **init** again (M3b/T3; the Luau engine does, so a play after a stop
    /// renders exactly like a fresh offline render). Default false: variables stay.
    fn fresh_on_reset(&self) -> bool {
        false
    }

    /// Memory the instance holds now, bytes (for [`Budget::memory_bytes`]).
    fn memory_used(&self) -> usize {
        0
    }

    /// The instance's limits, given by the host once, before **init** (M3b/T3). An engine
    /// that can enforce the memory cap itself (Luau's allocator limit) does so; the host
    /// still checks [`ScriptEngine::memory_used`] after every callback.
    fn set_budget(&mut self, budget: Budget) {
        let _ = budget;
    }

    /// `Some(reason)` once the engine cannot run again (its script did not compile, its top
    /// level failed, or it reached the memory cap): the host stops it for good and the
    /// instrument plays unscripted (M3b/T3). Checked after every callback.
    fn stopped(&self) -> Option<String> {
        None
    }

    /// The instrument the script runs in (M3b/T5), given by the host once, before **init**,
    /// when the sampler supplied it. Default: ignored.
    fn set_instrument(&mut self, info: &InstrumentInfo) {
        let _ = info;
    }

    /// The script's persistent values when they changed since the last call (M3b/T5: KSP
    /// `make_persistent`), checked by the host after every callback. The control side writes
    /// them back into the instrument model (`InstrumentScript.persistent`); never the audio
    /// thread. Default: none.
    fn take_persistent(&mut self) -> Option<Vec<(String, PersistentValue)>> {
        None
    }

    /// The control values the engine was last told by the host, by control id: what its
    /// persistent values are based on. Kept with every report, so the control side can tell
    /// a report made before the latest control move from one made after it. Values the
    /// script itself gave a control are not in it. Default: none.
    fn told_controls(&self) -> Vec<(u32, f32)> {
        Vec::new()
    }
}

/// Makes the engine for a script: `(language, source)` to an engine, or the reason it cannot
/// run (shown in the script log; the instrument then plays unscripted). Called **on the
/// script thread**. The default is [`crate::create_engine`]; tests install their own (the
/// Rust test engine is not a saved language).
pub type ScriptFactory =
    Arc<dyn Fn(&str, &str) -> Result<Box<dyn ScriptEngine>, String> + Send + Sync>;

/// The incoming note a note or release callback is handling.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Current {
    pub id: NoteId,
    pub key: u8,
    pub velocity: f32,
    pub pan: f32,
    pub tune: f32,
    pub volume: f32,
    pub ignored: bool,
    /// The groups that may play it ([`ALL_GROUPS`] unless the script narrowed them).
    pub groups: u64,
}

/// The note bookkeeping a callback reads (committed state of the host).
pub(crate) struct Notes {
    /// Sounding notes the host started or let through: id -> (key, parent).
    pub sounding: HashMap<NoteId, (u8, Option<NoteId>)>,
}

/// What a callback asked for, committed only if it finishes inside its budget.
#[derive(Default)]
pub(crate) struct Pending {
    pub actions: Vec<Stamped<ScriptAction>>,
    /// Timers: (due, token).
    pub timers: Vec<(SampleTime, u64)>,
    /// Notes started with a duration: (release time, id, key).
    pub releases: Vec<(SampleTime, NoteId, u8)>,
    /// Notes started by this callback: (id, key, parent).
    pub started: Vec<(NoteId, u8, Option<NoteId>)>,
}

impl Pending {
    pub fn clear(&mut self) {
        self.actions.clear();
        self.timers.clear();
        self.releases.clear();
        self.started.clear();
    }
}

/// What an engine acts through during one callback. Every action is stamped at
/// [`Ctx::now`]; nothing takes effect unless the callback finishes inside its budget.
pub struct Ctx<'a> {
    pub(crate) now: SampleTime,
    pub(crate) sample_rate: f64,
    pub(crate) used: u64,
    pub(crate) limit: u64,
    pub(crate) rng: &'a mut u64,
    pub(crate) next_note: &'a mut u32,
    pub(crate) current: Option<&'a mut Current>,
    pub(crate) notes: &'a Notes,
    pub(crate) pending: &'a mut Pending,
    pub(crate) log: &'a mut Vec<LogLine>,
}

impl Ctx<'_> {
    /// The callback's time.
    pub fn now(&self) -> SampleTime {
        self.now
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// The id of the note this note or release callback is handling.
    pub fn event_id(&self) -> Option<NoteId> {
        self.current.as_ref().map(|c| c.id)
    }

    /// Counts `points` interrupt points against the callback's budget. `Err` once it is spent: the
    /// engine must stop the callback.
    pub fn charge(&mut self, points: u64) -> Result<(), Overrun> {
        self.used = self.used.saturating_add(points);
        if self.used > self.limit {
            Err(Overrun)
        } else {
            Ok(())
        }
    }

    /// Interrupt points charged so far in this callback.
    pub fn interrupts_used(&self) -> u64 {
        self.used
    }

    /// A seeded random number in `0.0..1.0` (the instance's stream; reset with the
    /// transport).
    pub fn random(&mut self) -> f64 {
        (crate::splitmix64(self.rng) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A seeded random integer in `lo..=hi`.
    pub fn random_range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo) as u64 + 1;
        lo + (crate::splitmix64(self.rng) % span) as i64
    }

    /// Ignores the incoming note (or its release): it does not play (or is not released).
    pub fn ignore_event(&mut self) {
        if let Some(c) = self.current.as_deref_mut() {
            c.ignored = true;
        }
    }

    /// Starts a note now. `duration` in frames releases it by itself; `None` keeps it until
    /// `parent` is released (or [`Ctx::release_note`]). A child of a parent that is no
    /// longer sounding does not start. Returns the new note's id.
    pub fn play_note(
        &mut self,
        key: u8,
        velocity: f32,
        duration: Option<u64>,
        parent: Option<NoteId>,
    ) -> NoteId {
        let id = SCRIPT_NOTE_BIT | (*self.next_note & !SCRIPT_NOTE_BIT);
        *self.next_note = self.next_note.wrapping_add(1) & !SCRIPT_NOTE_BIT;
        if let Some(p) = parent
            && !self.is_sounding(p)
        {
            return id;
        }
        let key = key.min(127);
        self.pending.actions.push(Stamped {
            time: self.now,
            item: ScriptAction::NoteOn {
                id,
                key,
                velocity: velocity.clamp(0.0, 1.0),
                tune: 0.0,
                volume: 0.0,
                pan: 0.0,
                groups: ALL_GROUPS,
            },
        });
        self.pending
            .started
            .push((id, key, if duration.is_none() { parent } else { None }));
        if let Some(d) = duration {
            self.pending.releases.push((self.now + d.max(1), id, key));
        }
        id
    }

    fn is_sounding(&self, id: NoteId) -> bool {
        if let Some(c) = self.current.as_deref()
            && c.id == id
        {
            return !c.ignored;
        }
        self.notes.sounding.contains_key(&id) || self.pending.started.iter().any(|s| s.0 == id)
    }

    fn key_of(&self, id: NoteId) -> Option<u8> {
        if let Some(c) = self.current.as_deref()
            && c.id == id
        {
            return Some(c.key);
        }
        self.notes
            .sounding
            .get(&id)
            .map(|s| s.0)
            .or_else(|| self.pending.started.iter().find(|s| s.0 == id).map(|s| s.1))
    }

    /// Releases a sounding note now (KSP `note_off`).
    pub fn release_note(&mut self, id: NoteId) {
        if let Some(key) = self.key_of(id) {
            self.pending.actions.push(Stamped {
                time: self.now,
                item: ScriptAction::NoteOff {
                    id,
                    key,
                    velocity: 0.0,
                },
            });
        }
    }

    /// Changes a note's tuning (semitones). On the note being handled before it plays,
    /// this shapes the note itself; otherwise it changes the sounding voices.
    pub fn change_tune(&mut self, id: NoteId, semitones: f32, relative: bool) {
        if let Some(c) = self.current.as_deref_mut()
            && c.id == id
        {
            c.tune = if relative {
                c.tune + semitones
            } else {
                semitones
            };
            return;
        }
        self.push(ScriptAction::Tune {
            id,
            semitones,
            relative,
        });
    }

    /// Changes the key of the note being handled, before it plays (KSP `change_note`). False
    /// (and nothing changes) when `id` is not that note.
    pub fn change_note(&mut self, id: NoteId, key: u8) -> bool {
        match self.current.as_deref_mut() {
            Some(c) if c.id == id => {
                c.key = key.min(127);
                true
            }
            _ => false,
        }
    }

    /// Changes the velocity (0..=1) of the note being handled, before it plays (KSP
    /// `change_velo`). False when `id` is not that note.
    pub fn change_velocity(&mut self, id: NoteId, velocity: f32) -> bool {
        match self.current.as_deref_mut() {
            Some(c) if c.id == id => {
                c.velocity = velocity.clamp(0.0, 1.0);
                true
            }
            _ => false,
        }
    }

    /// Sets which groups may play the note being handled ([`ScriptAction::NoteOn::groups`];
    /// KSP `allow_group`/`disallow_group`). No effect outside a note callback.
    pub fn set_groups(&mut self, groups: u64) {
        if let Some(c) = self.current.as_deref_mut() {
            c.groups = groups;
        }
    }

    /// Changes a note's volume (dB), as [`Ctx::change_tune`].
    pub fn change_volume(&mut self, id: NoteId, db: f32, relative: bool) {
        if let Some(c) = self.current.as_deref_mut()
            && c.id == id
        {
            c.volume = if relative { c.volume + db } else { db };
            return;
        }
        self.push(ScriptAction::Volume { id, db, relative });
    }

    /// Changes a note's pan (-1..=1), as [`Ctx::change_tune`].
    pub fn change_pan(&mut self, id: NoteId, pan: f32, relative: bool) {
        if let Some(c) = self.current.as_deref_mut()
            && c.id == id
        {
            c.pan = if relative { c.pan + pan } else { pan };
            return;
        }
        self.push(ScriptAction::Pan { id, pan, relative });
    }

    /// Sets a group parameter (`group` = the model's group id).
    pub fn set_group_param(&mut self, group: u32, param: EngineParam, value: f32) {
        self.push(ScriptAction::GroupParam {
            group,
            param,
            value,
        });
    }

    /// Sets a zone parameter (`zone` = the model's zone id).
    pub fn set_zone_param(&mut self, zone: u32, param: EngineParam, value: f32) {
        self.push(ScriptAction::ZoneParam { zone, param, value });
    }

    /// Moves an instrument control (`control` = the model's control id).
    pub fn set_control(&mut self, control: u32, value: f32) {
        self.push(ScriptAction::Control { control, value });
    }

    /// Calls the timer callback with `token` `after` frames from now (`wait` in Luau and
    /// KSP). Sample time, never wall time.
    pub fn set_timer(&mut self, after: u64, token: u64) {
        self.pending.timers.push((self.now + after, token));
    }

    /// Writes a line to the script log.
    pub fn log(&mut self, level: LogLevel, line: Option<u32>, message: impl Into<String>) {
        self.log.push(LogLine {
            time: self.now,
            level,
            line,
            message: message.into(),
        });
    }

    fn push(&mut self, item: ScriptAction) {
        self.pending.actions.push(Stamped {
            time: self.now,
            item,
        });
    }
}
