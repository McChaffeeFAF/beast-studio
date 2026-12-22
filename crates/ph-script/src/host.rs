//! [`ScriptHost`]: one engine, one instrument instance, one fixed schedule.
//!
//! The host is plain single-threaded code: given the same inputs in the same order it gives
//! the same actions. [`crate::link`] runs it on the script thread.
//!
//! # Inputs ([`Input`])
//!
//! - **`Event`** (sequenced, from the song): queued until a horizon passes it, then run in
//!   time order with the timers. Sequenced events must arrive in time order and before any
//!   horizon at or after their time (the engine's lookahead guarantees it).
//! - **`Live`** (a keyboard, a preview): run as soon as it arrives, at its own time.
//! - **`Horizon(h)`**: every queued event and every timer due before `h` runs, in order:
//!   by time; timers before events at the same time; timers in the order set, events in the
//!   order they arrived. So the same events give the same actions however the horizons cut
//!   them.
//! - **`Reset(t)`**: the transport was reset: queued events, timers and note bookkeeping are
//!   dropped, the random stream returns to its seed, time restarts at `t`.
//!
//! # Notes
//!
//! An incoming note plays unless the note callback ignores it, with the tune, volume and pan
//! changes the callback made to it ([`crate::Ctx::change_tune`] on the note's own id). Its
//! release releases it and the child notes started for it without a duration
//! ([`crate::Ctx::play_note`]), unless the release callback ignores the release.
//!
//! # Failures
//!
//! A callback that runs past its budget, or fails, is stopped: **everything it did is
//! dropped** (actions, timers, notes) and the triggering note plays or releases as if there
//! were no script. The error is logged with its time and line. Going over the memory cap
//! stops the script for good: from then on every event passes through unscripted.

use crate::engine::{Budget, Ctx, Current, Notes, Pending, ScriptEngine, ScriptError};
use crate::types::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

/// What the host consumes. `Copy`: it crosses threads through a preallocated queue.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Input {
    Event(Stamped<ScriptEvent>),
    Live(Stamped<ScriptEvent>),
    Horizon(SampleTime),
    Reset(SampleTime),
}

/// A host's fixed settings.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct HostConfig {
    pub sample_rate: f64,
    /// The instance's random seed ([`crate::script_seed`] of the node's render seed).
    pub seed: u64,
    pub budget: Budget,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum TimerKind {
    User(u64),
    /// A note played with a duration ends.
    Release(NoteId, u8),
}

/// Runs one [`ScriptEngine`] on a fixed schedule.
pub struct ScriptHost {
    engine: Option<Box<dyn ScriptEngine>>,
    cfg: HostConfig,
    rng: u64,
    next_note: u32,
    horizon: SampleTime,
    seq: u64,
    /// Sequenced events not yet run: (time, arrival, event), sorted.
    queue: VecDeque<(SampleTime, u64, ScriptEvent)>,
    /// Due timers: (time, order set, what).
    timers: BinaryHeap<Reverse<(SampleTime, u64, TimerKind)>>,
    timer_seq: u64,
    notes: Notes,
    pending: Pending,
    log: Vec<LogLine>,
    /// Incoming notes the script ignored, so their releases are ignored too.
    ignored_ons: HashSet<NoteId>,
    /// Actions the init callback made, delivered with the first input.
    init_out: Vec<Stamped<ScriptAction>>,
    overruns: u64,
    /// Persistent values the engine reported and nobody took yet (M3b/T5).
    persistent: Option<PersistentReport>,
}

/// Persistent values an engine reported, with the control values it had been told by then
/// ([`ScriptEngine::told_controls`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersistentReport {
    pub values: Vec<(String, PersistentValue)>,
    pub told: Vec<(u32, f32)>,
}

impl ScriptHost {
    /// A host around `engine`; runs its **init** callback at time 0.
    pub fn new(engine: Box<dyn ScriptEngine>, cfg: HostConfig) -> Self {
        Self::with_instrument(engine, cfg, None)
    }

    /// [`ScriptHost::new`], first telling the engine about its instrument
    /// ([`ScriptEngine::set_instrument`], M3b/T5).
    pub fn with_instrument(
        mut engine: Box<dyn ScriptEngine>,
        cfg: HostConfig,
        instrument: Option<&InstrumentInfo>,
    ) -> Self {
        if let Some(info) = instrument {
            engine.set_instrument(info);
        }
        let mut h = ScriptHost {
            engine: Some(engine),
            cfg,
            rng: cfg.seed,
            next_note: 0,
            horizon: 0,
            seq: 0,
            queue: VecDeque::new(),
            timers: BinaryHeap::new(),
            timer_seq: 0,
            notes: Notes {
                sounding: HashMap::new(),
            },
            pending: Pending::default(),
            log: Vec::new(),
            ignored_ons: HashSet::new(),
            init_out: Vec::new(),
            overruns: 0,
            persistent: None,
        };
        if let Some(e) = h.engine.as_mut() {
            e.set_budget(cfg.budget);
        }
        let mut out = Vec::new();
        h.callback(0, None, &mut out);
        h.init_out = out;
        h
    }

    /// A host whose script could not be made (`why`, logged as an error): it passes every
    /// note through unscripted.
    pub fn failed(cfg: HostConfig, why: &str) -> Self {
        let mut h = ScriptHost::new(Box::new(NoEngine), cfg);
        h.engine = None;
        h.init_out.clear();
        h.log.clear();
        h.log.push(LogLine {
            time: 0,
            level: LogLevel::Error,
            line: None,
            message: format!("the script cannot run: {why}; the instrument plays unscripted"),
        });
        h
    }

    /// The engine's language (`luau`, `ksp`, `test`), or `None` once the script was stopped.
    pub fn language(&self) -> Option<&str> {
        self.engine.as_deref().map(|e| e.language())
    }

    /// True while the script runs (it stops for good at the memory cap).
    pub fn running(&self) -> bool {
        self.engine.is_some()
    }

    /// Callbacks stopped for running past their budget so far.
    pub fn overruns(&self) -> u64 {
        self.overruns
    }

    /// The engine's persistent values, when they changed since the last call (M3b/T5).
    pub fn take_persistent(&mut self) -> Option<PersistentReport> {
        self.persistent.take()
    }

    /// Log lines since the last call.
    pub fn take_log(&mut self) -> Vec<LogLine> {
        std::mem::take(&mut self.log)
    }

    /// Every action stamped before this time has been produced, for the inputs consumed so
    /// far ([`SampleTime::MAX`] when nothing is pending).
    pub fn covered(&self) -> SampleTime {
        let t = self.timers.peek().map(|Reverse(t)| t.0);
        let q = self.queue.front().map(|e| e.0);
        match (t, q) {
            (None, None) => SampleTime::MAX,
            (a, b) => self.horizon.max(
                a.unwrap_or(SampleTime::MAX)
                    .min(b.unwrap_or(SampleTime::MAX)),
            ),
        }
    }

    /// Consumes one input, appending the actions it produces to `out`, in time order.
    pub fn input(&mut self, input: Input, out: &mut Vec<Stamped<ScriptAction>>) {
        if !self.init_out.is_empty() && !matches!(input, Input::Reset(_)) {
            out.append(&mut self.init_out);
        }
        match input {
            Input::Event(e) if e.time >= self.horizon => {
                self.seq += 1;
                let at = self
                    .queue
                    .partition_point(|q| (q.0, q.1) <= (e.time, self.seq));
                self.queue.insert(at, (e.time, self.seq, e.item));
            }
            Input::Event(e) | Input::Live(e) => {
                self.callback(e.time, Some(e.item), out);
                let h = self.horizon;
                self.run_until(h, out);
            }
            Input::Horizon(h) => {
                if h > self.horizon {
                    self.run_until(h, out);
                    self.horizon = h;
                }
            }
            Input::Reset(t) => {
                self.queue.clear();
                self.timers.clear();
                self.notes.sounding.clear();
                self.ignored_ons.clear();
                // what init did is still owed (a group parameter or control it set): it is
                // delivered at the reset's time with the first input after it (M3b/T3; the
                // engine always resets at play start, before any event)
                for a in &mut self.init_out {
                    a.time = t;
                }
                self.init_out.retain(|a| {
                    !matches!(
                        a.item,
                        ScriptAction::NoteOn { .. } | ScriptAction::NoteOff { .. }
                    )
                });
                self.rng = self.cfg.seed;
                self.next_note = 0;
                self.horizon = t;
                let mut fresh = false;
                if let Some(e) = self.engine.as_mut() {
                    e.reset();
                    fresh = e.fresh_on_reset();
                }
                if fresh {
                    // a new instance: init again, its actions owed to the first input
                    let mut out = Vec::new();
                    self.callback(t, None, &mut out);
                    self.init_out = out;
                }
            }
        }
    }

    /// Runs every queued event and timer due before `h`, in schedule order.
    fn run_until(&mut self, h: SampleTime, out: &mut Vec<Stamped<ScriptAction>>) {
        loop {
            let t = self.timers.peek().map(|Reverse(t)| t.0).filter(|t| *t < h);
            let q = self.queue.front().map(|e| e.0).filter(|t| *t < h);
            match (t, q) {
                (Some(tt), qt) if qt.is_none_or(|qt| tt <= qt) => {
                    let Reverse((time, _, kind)) = self.timers.pop().expect("peeked");
                    match kind {
                        TimerKind::User(token) => {
                            self.callback(time, Some(ScriptEvent::Timer { token }), out)
                        }
                        TimerKind::Release(id, key) => {
                            if self.notes.sounding.contains_key(&id) {
                                self.release(time, id, key, out);
                            }
                        }
                    }
                }
                (_, Some(_)) => {
                    let (time, _, ev) = self.queue.pop_front().expect("peeked");
                    self.callback(time, Some(ev), out);
                }
                _ => break,
            }
        }
    }

    /// Releases a sounding note and its children (no duration), recursively.
    fn release(
        &mut self,
        time: SampleTime,
        id: NoteId,
        key: u8,
        out: &mut Vec<Stamped<ScriptAction>>,
    ) {
        let mut stack = vec![(id, key)];
        while let Some((id, key)) = stack.pop() {
            if self.notes.sounding.remove(&id).is_none() {
                continue;
            }
            out.push(Stamped {
                time,
                item: ScriptAction::NoteOff {
                    id,
                    key,
                    velocity: 0.0,
                },
            });
            let mut children: Vec<(NoteId, u8)> = self
                .notes
                .sounding
                .iter()
                .filter(|(_, s)| s.1 == Some(id))
                .map(|(c, s)| (*c, s.0))
                .collect();
            children.sort_unstable();
            stack.extend(children.into_iter().rev());
        }
    }

    /// Runs one callback (`None` = init) at `time` and commits or drops what it did.
    fn callback(
        &mut self,
        time: SampleTime,
        event: Option<ScriptEvent>,
        out: &mut Vec<Stamped<ScriptAction>>,
    ) {
        let mut current = match event {
            Some(ScriptEvent::NoteOn {
                id,
                key,
                velocity,
                pan,
                tune,
            }) => Some(Current {
                id,
                key,
                velocity,
                pan,
                tune,
                volume: 0.0,
                ignored: false,
                groups: ALL_GROUPS,
            }),
            Some(ScriptEvent::NoteOff { id, key, velocity }) => Some(Current {
                id,
                key,
                velocity,
                pan: 0.0,
                tune: 0.0,
                volume: 0.0,
                ignored: false,
                groups: ALL_GROUPS,
            }),
            _ => None,
        };
        let failure = match self.engine.as_mut() {
            None => Some(None),
            Some(engine) => {
                self.pending.clear();
                let mut ctx = Ctx {
                    now: time,
                    sample_rate: self.cfg.sample_rate,
                    used: 0,
                    limit: self.cfg.budget.interrupts,
                    rng: &mut self.rng,
                    next_note: &mut self.next_note,
                    current: current.as_mut(),
                    notes: &self.notes,
                    pending: &mut self.pending,
                    log: &mut self.log,
                };
                let r = match event {
                    None => engine.init(&mut ctx),
                    Some(e) => engine.on_event(&e, &mut ctx),
                };
                let used = ctx.used;
                let name = event.map_or(Callback::Init, |e| e.callback()).name();
                let err = match r {
                    Ok(()) if used <= self.cfg.budget.interrupts => None,
                    Ok(()) => Some(ScriptError::overrun()),
                    Err(e) => Some(e),
                };
                if let Some(e) = &err {
                    let message = if e.overrun {
                        self.overruns += 1;
                        format!(
                            "the {name} callback ran past its budget of {} interrupt points and was stopped; what it did is dropped",
                            self.cfg.budget.interrupts
                        )
                    } else {
                        format!("{name} callback: {}", e.message)
                    };
                    self.log.push(LogLine {
                        time,
                        level: LogLevel::Error,
                        line: e.line,
                        message,
                    });
                }
                if let Some(values) = engine.take_persistent() {
                    self.persistent = Some(PersistentReport {
                        values,
                        told: engine.told_controls(),
                    });
                }
                let mem = engine.memory_used();
                if let Some(why) = engine.stopped() {
                    self.log.push(LogLine {
                        time,
                        level: LogLevel::Error,
                        line: None,
                        message: format!(
                            "the script is stopped ({why}); the instrument plays unscripted"
                        ),
                    });
                    self.engine = None;
                    Some(err)
                } else if mem > self.cfg.budget.memory_bytes {
                    self.log.push(LogLine {
                        time,
                        level: LogLevel::Error,
                        line: None,
                        message: format!(
                            "the script uses {mem} bytes, over its cap of {}; it is stopped and the instrument plays unscripted",
                            self.cfg.budget.memory_bytes
                        ),
                    });
                    self.engine = None;
                    Some(err)
                } else {
                    err.map(Some)
                }
            }
        };
        let ok = failure.is_none();
        let current = current.filter(|_| ok);
        // the triggering note first, then what the callback did
        match event {
            Some(ScriptEvent::NoteOn {
                id,
                key,
                velocity,
                pan,
                tune,
            }) => {
                let c = current.unwrap_or(Current {
                    id,
                    key,
                    velocity,
                    pan,
                    tune,
                    volume: 0.0,
                    ignored: false,
                    groups: ALL_GROUPS,
                });
                if c.ignored {
                    self.ignored_ons.insert(id);
                } else {
                    // the key the callback left it on (KSP `change_note`)
                    self.notes.sounding.insert(id, (c.key, None));
                    out.push(Stamped {
                        time,
                        item: ScriptAction::NoteOn {
                            id,
                            key: c.key,
                            velocity: c.velocity,
                            tune: c.tune,
                            volume: c.volume,
                            pan: c.pan,
                            groups: c.groups,
                        },
                    });
                }
            }
            Some(ScriptEvent::NoteOff { id, key, velocity })
                if !current.is_some_and(|c| c.ignored) =>
            {
                if self.notes.sounding.contains_key(&id) {
                    let key = self.notes.sounding[&id].0;
                    self.release(time, id, key, out);
                } else if !self.ignored_ons.remove(&id) {
                    // a note the script never saw start (it began before a reset, such as a
                    // held preview key when play starts): its release plays as it came
                    out.push(Stamped {
                        time,
                        item: ScriptAction::NoteOff { id, key, velocity },
                    });
                }
            }
            _ => {}
        }
        if ok {
            self.commit(out);
        }
    }

    fn commit(&mut self, out: &mut Vec<Stamped<ScriptAction>>) {
        let p = std::mem::take(&mut self.pending);
        for (id, key, parent) in &p.started {
            self.notes.sounding.insert(*id, (*key, *parent));
        }
        for a in &p.actions {
            match a.item {
                ScriptAction::NoteOff { id, key, .. } => {
                    if self.notes.sounding.contains_key(&id) {
                        self.release(a.time, id, key, out);
                    }
                }
                _ => out.push(*a),
            }
        }
        for (t, token) in &p.timers {
            self.timer_seq += 1;
            self.timers
                .push(Reverse((*t, self.timer_seq, TimerKind::User(*token))));
        }
        for (t, id, key) in &p.releases {
            self.timer_seq += 1;
            self.timers
                .push(Reverse((*t, self.timer_seq, TimerKind::Release(*id, *key))));
        }
        self.pending = p;
        self.pending.clear();
    }
}

/// The placeholder [`ScriptHost::failed`] builds around.
struct NoEngine;

impl ScriptEngine for NoEngine {
    fn language(&self) -> &str {
        "none"
    }
    fn init(&mut self, _: &mut Ctx<'_>) -> Result<(), ScriptError> {
        Ok(())
    }
    fn on_event(&mut self, _: &ScriptEvent, _: &mut Ctx<'_>) -> Result<(), ScriptError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::HarmonyEngine;

    fn cfg() -> HostConfig {
        HostConfig {
            sample_rate: 48_000.0,
            seed: crate::script_seed(7),
            budget: Budget::default(),
        }
    }

    fn note(time: SampleTime, id: NoteId, key: u8) -> Stamped<ScriptEvent> {
        Stamped {
            time,
            item: ScriptEvent::NoteOn {
                id,
                key,
                velocity: 0.8,
                pan: 0.0,
                tune: 0.0,
            },
        }
    }

    fn off(time: SampleTime, id: NoteId, key: u8) -> Stamped<ScriptEvent> {
        Stamped {
            time,
            item: ScriptEvent::NoteOff {
                id,
                key,
                velocity: 0.0,
            },
        }
    }

    fn song() -> Vec<Stamped<ScriptEvent>> {
        let mut v = Vec::new();
        for i in 0..24u32 {
            let t = i as u64 * 1500;
            v.push(note(t, i * 2, 48 + (i % 12) as u8));
            v.push(off(t + 1200, i * 2, 48 + (i % 12) as u8));
        }
        v.sort_by_key(|e| e.time);
        v
    }

    /// Feeds `events` with a horizon every `step` frames (each event sent before the horizon
    /// that passes it, as the engine's lookahead does).
    fn run(
        engine: HarmonyEngine,
        events: &[Stamped<ScriptEvent>],
        step: u64,
    ) -> Vec<Stamped<ScriptAction>> {
        let mut h = ScriptHost::new(Box::new(engine), cfg());
        let mut out = Vec::new();
        let mut k = 0;
        let mut t = 0;
        while t < 60_000 {
            t += step;
            while k < events.len() && events[k].time < t {
                h.input(Input::Event(events[k]), &mut out);
                k += 1;
            }
            h.input(Input::Horizon(t), &mut out);
        }
        out
    }

    #[test]
    fn how_horizons_cut_the_input_never_changes_the_actions() {
        let e = || HarmonyEngine::new(7, 300);
        let a = run(e(), &song(), 64);
        let b = run(e(), &song(), 1000);
        let c = run(e(), &song(), 4096);
        assert!(a.len() > 90, "notes, harmonies and releases: {}", a.len());
        assert_eq!(a, b);
        assert_eq!(a, c);
        // a harmony a fifth up, 300 frames late, with a seeded velocity, released with
        // its parent
        let first = a
            .iter()
            .find(
                |x| matches!(x.item, ScriptAction::NoteOn { id, .. } if id & SCRIPT_NOTE_BIT != 0),
            )
            .unwrap();
        assert_eq!(first.time, 300);
        let ScriptAction::NoteOn { key, velocity, .. } = first.item else {
            unreachable!()
        };
        assert_eq!(key, 55);
        assert!(velocity > 0.39 && velocity < 0.81, "{velocity}");
        let offs = a
            .iter()
            .filter(|x| x.time == 1200 && matches!(x.item, ScriptAction::NoteOff { .. }))
            .count();
        assert_eq!(offs, 2, "the note and its harmony end together");
    }

    #[test]
    fn a_reset_restarts_the_random_stream() {
        let ev = song();
        let mut h = ScriptHost::new(Box::new(HarmonyEngine::new(7, 0)), cfg());
        let mut a = Vec::new();
        for e in &ev[..6] {
            h.input(Input::Event(*e), &mut a);
        }
        h.input(Input::Horizon(5000), &mut a);
        h.input(Input::Reset(0), &mut a);
        let mut b = Vec::new();
        for e in &ev[..6] {
            h.input(Input::Event(*e), &mut b);
        }
        h.input(Input::Horizon(5000), &mut b);
        assert_eq!(a, b);
    }

    #[test]
    fn an_overrun_drops_the_callback_and_lets_the_note_through() {
        let mut e = HarmonyEngine::new(7, 0);
        e.burn_key = Some(60);
        let mut h = ScriptHost::new(Box::new(e), cfg());
        let mut out = Vec::new();
        h.input(Input::Event(note(10, 1, 60)), &mut out);
        h.input(Input::Event(note(20, 2, 62)), &mut out);
        h.input(Input::Horizon(100), &mut out);
        let ons: Vec<(u64, u32, u8)> = out
            .iter()
            .filter_map(|a| match a.item {
                ScriptAction::NoteOn { id, key, .. } => Some((a.time, id, key)),
                _ => None,
            })
            .collect();
        // note 60 passes through unscripted (no harmony); note 62 gets its harmony
        assert_eq!(ons.len(), 3, "{ons:?}");
        assert_eq!((ons[0].0, ons[0].1, ons[0].2), (10, 1, 60));
        assert_eq!((ons[1].1, ons[1].2), (2, 62));
        assert_eq!(ons[2].2, 69);
        assert_eq!(h.overruns(), 1);
        let log = h.take_log();
        let err = log.iter().find(|l| l.level == LogLevel::Error).unwrap();
        assert_eq!(err.time, 10);
        assert!(err.message.contains("budget"), "{}", err.message);
    }

    #[test]
    fn the_memory_cap_stops_the_script_for_good() {
        let mut e = HarmonyEngine::new(7, 0);
        e.memory = 1 << 30;
        let mut h = ScriptHost::new(Box::new(e), cfg());
        assert!(!h.running());
        let mut out = Vec::new();
        h.input(Input::Event(note(0, 1, 60)), &mut out);
        h.input(Input::Horizon(10), &mut out);
        assert_eq!(out.len(), 1, "passes through: {out:?}");
        assert!(h.take_log().iter().any(|l| l.message.contains("cap")));
    }

    #[test]
    fn live_input_runs_at_once_and_late() {
        let mut h = ScriptHost::new(Box::new(HarmonyEngine::new(12, 0)), cfg());
        let mut out = Vec::new();
        h.input(Input::Horizon(10_000), &mut out);
        h.input(Input::Live(note(500, 3, 60)), &mut out);
        assert_eq!(out.len(), 2, "the note and its octave at once: {out:?}");
        assert!(out.iter().all(|a| a.time == 500));
        assert_eq!(h.covered(), SampleTime::MAX);
    }
}
