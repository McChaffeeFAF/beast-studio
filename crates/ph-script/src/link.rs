//! The script thread and the lock-free link between it and the audio thread.
//!
//! ```text
//!  engine scheduler ──ScriptFeed──▶ ScriptPort ──inputs──▶ Worker (ScriptHost) on the
//!  (lookahead: song notes,          (in the sampler,       script thread
//!   horizons, resets)                audio thread)  ◀──actions──
//! ```
//!
//! - The **engine** sends sequenced events through a [`ScriptFeed`] [`LOOKAHEAD_FRAMES`]
//!   ahead of the audio thread, then a horizon; on a transport reset (stop, seek, play
//!   start) it sends a reset first.
//! - The **sampler** owns the [`ScriptPort`]. Each block it forwards the feed, sends live
//!   input stamped one block late ([`ScriptPort::live`]), and takes the actions due in the
//!   block ([`ScriptPort::take`]). Only `Copy` values cross, through preallocated `rtrb`
//!   rings; the audio side never allocates, locks or does I/O (waking the thread is an
//!   `unpark`, as the prefetch thread does).
//! - The **[`ScriptThread`]** (one per engine) runs every registered [`Worker`]: it consumes
//!   inputs in order, runs the [`ScriptHost`], publishes how far it got, and moves log lines
//!   to the instance's [`ScriptLog`] for the control side.
//!
//! **Readiness.** A block `[start, end)` is ready when the worker has consumed every input
//! stamped before `end` that the port sent, and every action stamped before `end` exists
//! ([`ScriptHost::covered`]). Under [`ScriptPolicy::Live`] an unready block is a **script
//! underrun**: the block's own input events play unscripted, actions for it that come later
//! are dropped, and the underrun counter goes up. The audio thread never waits.

use crate::LOOKAHEAD_FRAMES;
use crate::engine::ScriptFactory;
use crate::host::{HostConfig, Input, ScriptHost};
use crate::types::*;
use rtrb::{Consumer, Producer, RingBuffer};
use std::collections::VecDeque;
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::Thread;
use std::time::{Duration, Instant};

/// Capacity of every ring and audio-side buffer, in messages.
pub const LINK_CAPACITY: usize = 8192;

/// How long a [`ScriptPolicy::Wait`] block waits for the script thread before it counts an
/// underrun (as streaming's `Wait`).
const WAIT_LIMIT: Duration = Duration::from_secs(5);
/// How long a [`ScriptPolicy::Sync`] block waits (an offline render: only a hung script
/// thread reaches it).
const SYNC_LIMIT: Duration = Duration::from_secs(60);

static SIM_WAIT_NS: AtomicU64 = AtomicU64::new(0);

/// Nanoseconds blocks have waited for the script thread under [`ScriptPolicy::Wait`] (the
/// simulated device keeping the oracle exact; never a real-time path).
pub fn sim_wait_nanos() -> u64 {
    SIM_WAIT_NS.load(Relaxed)
}

/// What the audio side does when a block's actions are not ready.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScriptPolicy {
    /// A real device: never wait; play the block unscripted and count a script underrun.
    Live,
    /// The simulated device: wake the script thread and wait for it (not real-time).
    Wait,
    /// Offline: wait for the script thread.
    Sync,
}

/// One action from the worker, tagged with the reset epoch it belongs to.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ScriptOut {
    pub epoch: u32,
    pub action: Stamped<ScriptAction>,
}

/// A script instance's log, for the control side (`sampler.script_log`). Holds the latest
/// [`ScriptLog::CAPACITY`] lines.
#[derive(Default)]
pub struct ScriptLog {
    inner: Mutex<LogInner>,
    /// The script runs (false before it is made, when it could not be made, or after its
    /// memory cap stopped it).
    running: AtomicBool,
    /// The script thread has tried to make the script (whether or not it could): until then
    /// `running` is false only because the instance is new.
    made: AtomicBool,
    /// The script's persistent values as it last reported them (M3b/T5), for the control
    /// side to write back into the instrument model.
    persistent: Mutex<Option<Vec<(String, PersistentValue)>>>,
}

#[derive(Default)]
struct LogInner {
    lines: VecDeque<LogLine>,
    total: u64,
}

impl ScriptLog {
    pub const CAPACITY: usize = 500;

    pub fn new() -> Arc<Self> {
        Arc::new(ScriptLog::default())
    }

    /// Appends lines (script thread or control thread; never the audio thread).
    pub fn push(&self, lines: impl IntoIterator<Item = LogLine>) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        for l in lines {
            g.total += 1;
            if g.lines.len() == Self::CAPACITY {
                g.lines.pop_front();
            }
            g.lines.push_back(l);
        }
    }

    /// The kept lines, oldest first, and how many were ever written.
    pub fn snapshot(&self) -> (Vec<LogLine>, u64) {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (g.lines.iter().cloned().collect(), g.total)
    }

    /// True while the script runs.
    pub fn running(&self) -> bool {
        self.running.load(Relaxed)
    }

    /// True once the script thread has tried to make the script (it then runs, or the log
    /// says why it could not).
    pub fn made(&self) -> bool {
        self.made.load(std::sync::atomic::Ordering::Acquire)
    }

    /// The persistent values the script last reported (`None` before it reported any).
    pub fn persistent(&self) -> Option<Vec<(String, PersistentValue)>> {
        self.persistent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Records the script's persistent values (script thread).
    pub fn set_persistent(&self, values: Vec<(String, PersistentValue)>) {
        *self.persistent.lock().unwrap_or_else(|e| e.into_inner()) = Some(values);
    }

    pub fn clear(&self) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.lines.clear();
    }
}

/// What the script thread needs to make an instance's engine there (engines are not
/// `Send`; the factory and the text are).
pub struct ScriptSpec {
    pub factory: ScriptFactory,
    pub language: String,
    pub source: String,
    pub config: HostConfig,
    /// What the engine may know about the instrument (M3b/T5), given to it before init.
    pub instrument: Option<std::sync::Arc<InstrumentInfo>>,
}

/// One script instance's shared end on the script thread. The [`ScriptHost`] itself lives
/// only on that thread (made there from the [`ScriptSpec`]).
pub struct Worker {
    io: Mutex<WorkerIo>,
    spec: Mutex<Option<ScriptSpec>>,
    /// Inputs consumed (with their outputs pushed).
    consumed: AtomicU64,
    /// [`ScriptHost::covered`] after the last consumed input (0 until the engine is made).
    covered: AtomicU64,
    log: Arc<ScriptLog>,
}

struct WorkerIo {
    rx: Consumer<Input>,
    tx: Producer<ScriptOut>,
    /// Outputs waiting for room in `tx`.
    carry: VecDeque<ScriptOut>,
    out: Vec<Stamped<ScriptAction>>,
    epoch: u32,
    /// The last input's outputs are not all in `tx` yet.
    owed: bool,
    /// [`ScriptHost::covered`] after the last input, published with `consumed` once its
    /// outputs are all in `tx` (never before: the audio side would take an empty block).
    covered: u64,
}

impl Worker {
    /// Makes the host from the spec. Script thread only.
    fn make_host(&self) -> Option<ScriptHost> {
        let spec = self.spec.lock().unwrap_or_else(|e| e.into_inner()).take()?;
        let mut host = match (spec.factory)(&spec.language, &spec.source) {
            Ok(engine) => {
                ScriptHost::with_instrument(engine, spec.config, spec.instrument.as_deref())
            }
            Err(why) => ScriptHost::failed(spec.config, &why),
        };
        self.log.push(host.take_log());
        if let Some(p) = host.take_persistent() {
            self.log.set_persistent(p);
        }
        self.log.running.store(host.running(), Relaxed);
        self.log
            .made
            .store(true, std::sync::atomic::Ordering::Release);
        self.covered.store(host.covered(), Release);
        Some(host)
    }

    /// Consumes what is waiting. Script thread only.
    fn step(&self, host: &mut ScriptHost) {
        let Ok(mut g) = self.io.try_lock() else {
            return;
        };
        let st = &mut *g;
        loop {
            // outputs of the last input first; it counts as consumed once they are all out
            while let Some(o) = st.carry.front().copied() {
                if st.tx.push(o).is_err() {
                    return;
                }
                st.carry.pop_front();
            }
            if st.owed {
                st.owed = false;
                self.covered.store(st.covered, Release);
                self.consumed.fetch_add(1, Release);
            }
            let Ok(input) = st.rx.pop() else {
                break;
            };
            if matches!(input, Input::Reset(_)) {
                st.epoch = st.epoch.wrapping_add(1);
            }
            host.input(input, &mut st.out);
            for a in st.out.drain(..) {
                st.carry.push_back(ScriptOut {
                    epoch: st.epoch,
                    action: a,
                });
            }
            st.covered = host.covered();
            st.owed = true;
        }
        if let Some(p) = host.take_persistent() {
            self.log.set_persistent(p);
        }
        let log = host.take_log();
        if !log.is_empty() {
            self.log.push(log);
            self.log.running.store(host.running(), Relaxed);
        }
    }
}

struct Shared {
    workers: Mutex<Vec<Weak<Worker>>>,
    stop: AtomicBool,
    paused: AtomicBool,
    thread: OnceLock<Thread>,
}

impl Shared {
    fn wake(&self) {
        if let Some(t) = self.thread.get() {
            t.unpark();
        }
    }
}

/// The script thread: one per engine, started with the first script.
pub struct ScriptThread {
    shared: Arc<Shared>,
    handle: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Default for ScriptThread {
    fn default() -> Self {
        Self::new()
    }
}

impl ScriptThread {
    pub fn new() -> Self {
        ScriptThread {
            shared: Arc::new(Shared {
                workers: Mutex::new(Vec::new()),
                stop: AtomicBool::new(false),
                paused: AtomicBool::new(false),
                thread: OnceLock::new(),
            }),
            handle: Mutex::new(None),
        }
    }

    fn register(&self, w: &Arc<Worker>) {
        {
            let mut ws = self
                .shared
                .workers
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            ws.retain(|x| x.strong_count() > 0);
            ws.push(Arc::downgrade(w));
        }
        let mut h = self.handle.lock().unwrap_or_else(|e| e.into_inner());
        if h.is_none() {
            let shared = self.shared.clone();
            let handle = std::thread::Builder::new()
                .name("beast-script".into())
                // KSP checks and evaluates expression trees recursively (height capped)
                .stack_size(8 << 20)
                .spawn(move || run(shared))
                .expect("spawn the script thread");
            let _ = self.shared.thread.set(handle.thread().clone());
            *h = Some(handle);
        }
        self.shared.wake();
    }

    /// Tests: stops (or resumes) running scripts, to starve the audio side.
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Relaxed);
        self.shared.wake();
    }
}

impl Drop for ScriptThread {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.wake();
        if let Some(h) = self.handle.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = h.join();
        }
    }
}

/// Nanoseconds every script thread has spent running hosts (making engines and running
/// callbacks), for load measurements (M3b/T3: the perf bench reports the script thread's
/// load beside the audio thread's).
static BUSY_NANOS: AtomicU64 = AtomicU64::new(0);

/// See [`BUSY_NANOS`]: the script threads' busy time so far, process-wide.
pub fn script_busy_nanos() -> u64 {
    BUSY_NANOS.load(Relaxed)
}

/// The script thread's loop. Hosts (and their engines) are made, run and dropped here.
fn run(shared: Arc<Shared>) {
    let mut hosts: Vec<(Weak<Worker>, ScriptHost)> = Vec::new();
    while !shared.stop.load(Relaxed) {
        if !shared.paused.load(Relaxed) {
            let busy = std::time::Instant::now();
            let workers: Vec<Arc<Worker>> = shared
                .workers
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .filter_map(Weak::upgrade)
                .collect();
            // instances whose port is gone drop their engine here, on this thread
            hosts.retain(|(w, _)| w.strong_count() > 0);
            for w in &workers {
                if let Some(h) = w.make_host() {
                    hosts.push((Arc::downgrade(w), h));
                }
            }
            for (w, h) in &mut hosts {
                if let Some(w) = w.upgrade() {
                    w.step(h);
                }
            }
            BUSY_NANOS.fetch_add(busy.elapsed().as_nanos() as u64, Relaxed);
        }
        std::thread::park_timeout(Duration::from_millis(5));
    }
}

/// The engine's end of the link: sequenced events (the lookahead), horizons and resets.
/// Audio thread; never allocates.
pub struct ScriptFeed {
    tx: Producer<Input>,
}

impl ScriptFeed {
    /// A sequenced event (time order; before any horizon at or after its time).
    pub fn event(&mut self, time: SampleTime, item: ScriptEvent) {
        let _ = self.tx.push(Input::Event(Stamped { time, item }));
    }

    /// Every sequenced event before `time` has been sent.
    pub fn horizon(&mut self, time: SampleTime) {
        let _ = self.tx.push(Input::Horizon(time));
    }

    /// The transport was reset; time restarts at `time`.
    pub fn reset(&mut self, time: SampleTime) {
        let _ = self.tx.push(Input::Reset(time));
    }

    /// Live input that reached the engine at `time` (a controller moved on a keyboard): the
    /// port stamps it one block later, as [`ScriptPort::live`] does (M3b/T3). Observed only:
    /// it is not played unscripted on an underrun.
    pub fn live(&mut self, time: SampleTime, item: ScriptEvent) {
        let _ = self.tx.push(Input::Live(Stamped { time, item }));
    }
}

/// What [`ScriptPort::take`] did for a block.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// The script's actions for the block.
    Scripted,
    /// A script underrun: the block's input events, unscripted.
    Unscripted,
}

/// The sampler's end of the link. Audio thread; never allocates, locks or waits (except
/// under [`ScriptPolicy::Wait`] / [`ScriptPolicy::Sync`], which are not real-time).
pub struct ScriptPort {
    feed: Consumer<Input>,
    tx: Producer<Input>,
    rx: Consumer<ScriptOut>,
    worker: Arc<Worker>,
    thread: Arc<Shared>,
    policy: ScriptPolicy,
    underruns: Arc<AtomicU64>,
    /// Inputs sent to the worker.
    sent: u64,
    /// Sequence number of the last reset sent.
    reset_seq: u64,
    epoch: u32,
    /// Inputs not yet played (scripted or not): (time, sequence number, event).
    pending: VecDeque<(SampleTime, u64, ScriptEvent)>,
    /// Actions received, in time order.
    outs: VecDeque<Stamped<ScriptAction>>,
    horizon: SampleTime,
    /// Actions stamped before this were played unscripted (an underrun) and are dropped.
    skip_below: SampleTime,
    live_latency: u64,
    started: bool,
    /// How long a waiting policy waits for a block (`None`: [`WAIT_LIMIT`] or
    /// [`SYNC_LIMIT`]).
    wait_limit: Option<Duration>,
}

/// Creates the link for one script instance: the sampler's port and the engine's feed.
/// Nothing runs until [`ScriptPort::start`] hands over the [`ScriptSpec`] (at activation,
/// when the sample rate and seed are known); the engine is then made on the script thread,
/// which logs its init (or why it cannot run) to `log`. Control thread.
pub fn link(
    thread: &ScriptThread,
    policy: ScriptPolicy,
    underruns: Arc<AtomicU64>,
    log: Arc<ScriptLog>,
) -> (ScriptPort, ScriptFeed) {
    link_with(thread, policy, underruns, log, LINK_CAPACITY)
}

/// [`link`] with a chosen out-ring capacity (tests squeeze it).
fn link_with(
    thread: &ScriptThread,
    policy: ScriptPolicy,
    underruns: Arc<AtomicU64>,
    log: Arc<ScriptLog>,
    out_capacity: usize,
) -> (ScriptPort, ScriptFeed) {
    let (in_tx, in_rx) = RingBuffer::new(LINK_CAPACITY);
    let (out_tx, out_rx) = RingBuffer::new(out_capacity);
    let (feed_tx, feed_rx) = RingBuffer::new(LINK_CAPACITY);
    let worker = Arc::new(Worker {
        spec: Mutex::new(None),
        io: Mutex::new(WorkerIo {
            rx: in_rx,
            tx: out_tx,
            carry: VecDeque::new(),
            out: Vec::with_capacity(256),
            epoch: 0,
            owed: false,
            covered: 0,
        }),
        consumed: AtomicU64::new(0),
        covered: AtomicU64::new(0),
        log,
    });
    thread.register(&worker);
    (
        ScriptPort {
            feed: feed_rx,
            tx: in_tx,
            rx: out_rx,
            worker,
            thread: thread.shared.clone(),
            policy,
            underruns,
            sent: 0,
            reset_seq: 0,
            epoch: 0,
            pending: VecDeque::with_capacity(LINK_CAPACITY),
            outs: VecDeque::with_capacity(LINK_CAPACITY),
            horizon: 0,
            skip_below: 0,
            live_latency: 256,
            started: false,
            wait_limit: None,
        },
        ScriptFeed { tx: feed_tx },
    )
}

impl ScriptPort {
    /// Hands the script to the script thread, which makes its engine there. Once; later
    /// calls (a re-activation) are ignored, so an instance never gets two engines. Control
    /// thread.
    pub fn start(&mut self, spec: ScriptSpec) {
        if !self.started {
            self.started = true;
            *self.worker.spec.lock().unwrap_or_else(|e| e.into_inner()) = Some(spec);
            self.thread.wake();
        }
    }

    /// The live-input latency in frames: one block (`max_frames`). Set at activation.
    pub fn set_live_latency(&mut self, frames: u64) {
        self.live_latency = frames;
    }

    pub fn live_latency(&self) -> u64 {
        self.live_latency
    }

    /// How long a [`ScriptPolicy::Wait`] or [`ScriptPolicy::Sync`] block waits for the script
    /// thread before it counts an underrun (default 5 s and 60 s). Under `Sync` an underrun
    /// is a timeout, which an offline render reports as an error (M3b/T3). Control thread.
    pub fn set_wait_limit(&mut self, limit: Duration) {
        self.wait_limit = Some(limit);
    }

    fn send(&mut self, input: Input) -> bool {
        if self.tx.push(input).is_ok() {
            self.sent += 1;
            true
        } else {
            false
        }
    }

    fn keep(&mut self, time: SampleTime, item: ScriptEvent) {
        if self.pending.len() < self.pending.capacity() {
            self.pending.push_back((time, self.sent, item));
        }
    }

    /// Start of a block: forwards what the engine fed. Returns true when the feed held a
    /// reset (the sampler's own state is reset by the engine's all-notes-off as usual).
    pub fn begin(&mut self) -> bool {
        let mut reset = false;
        while let Ok(input) = self.feed.pop() {
            match input {
                Input::Event(e) => {
                    if self.send(input) {
                        self.keep(e.time, e.item);
                    }
                }
                Input::Horizon(h) => {
                    if h > self.horizon && self.send(input) {
                        self.horizon = h;
                    }
                }
                Input::Reset(t) => {
                    reset = true;
                    self.pending.clear();
                    self.outs.clear();
                    while self.rx.pop().is_ok() {}
                    self.epoch = self.epoch.wrapping_add(1);
                    self.horizon = t;
                    self.skip_below = 0;
                    if self.send(input) {
                        self.reset_seq = self.sent;
                    }
                }
                Input::Live(e) => {
                    let _ = self.send(Input::Live(Stamped {
                        time: e.time + self.live_latency,
                        item: e.item,
                    }));
                }
            }
        }
        reset
    }

    /// Live input at `time` (the block's start plus the event's frame): stamped one block
    /// later and sent at once.
    pub fn live(&mut self, time: SampleTime, item: ScriptEvent) {
        let t = time + self.live_latency;
        if self.send(Input::Live(Stamped { time: t, item })) {
            self.keep(t, item);
        }
    }

    /// End of a block's inputs: declares the live horizon and wakes the script thread.
    pub fn end_inputs(&mut self, block_end: SampleTime) {
        let h = block_end + self.live_latency.min(LOOKAHEAD_FRAMES);
        if h > self.horizon && self.send(Input::Horizon(h)) {
            self.horizon = h;
        }
        self.thread.wake();
    }

    fn ready(&self, end: SampleTime) -> bool {
        // `consumed` first: `covered` is stored before it, for the same input
        let need = self
            .pending
            .iter()
            .filter(|p| p.0 < end)
            .map(|p| p.1)
            .max()
            .unwrap_or(0)
            .max(self.reset_seq);
        let consumed = self.worker.consumed.load(Acquire);
        consumed >= need && self.worker.covered.load(Acquire) >= end
    }

    fn drain(&mut self) {
        while let Ok(o) = self.rx.pop() {
            if o.epoch != self.epoch || o.action.time < self.skip_below {
                continue;
            }
            if self.outs.len() == self.outs.capacity() {
                continue;
            }
            let t = o.action.time;
            // mostly in order: insert from the back, after equal times
            let mut i = self.outs.len();
            while i > 0 && self.outs[i - 1].time > t {
                i -= 1;
            }
            self.outs.insert(i, o.action);
        }
    }

    /// The actions due in `[start, end)`, in time order, into `out` (up to its capacity).
    /// Never waits under [`ScriptPolicy::Live`]: an unready block yields the block's input
    /// events unscripted, counted as an underrun.
    pub fn take(
        &mut self,
        start: SampleTime,
        end: SampleTime,
        out: &mut Vec<Stamped<ScriptAction>>,
    ) -> Taken {
        let _ = start;
        // drain first (and while waiting): the worker may be blocked on a full out ring
        self.drain();
        let mut ready = self.ready(end);
        if !ready && self.policy != ScriptPolicy::Live {
            let limit = self
                .wait_limit
                .unwrap_or(if self.policy == ScriptPolicy::Wait {
                    WAIT_LIMIT
                } else {
                    SYNC_LIMIT
                });
            let t0 = Instant::now();
            while !ready && t0.elapsed() < limit {
                self.thread.wake();
                std::thread::yield_now();
                self.drain();
                ready = self.ready(end);
            }
            if self.policy == ScriptPolicy::Wait {
                SIM_WAIT_NS.fetch_add(t0.elapsed().as_nanos() as u64, Relaxed);
            }
        }
        if ready {
            self.drain();
            while let Some(a) = self.outs.front() {
                if a.time >= end || out.len() == out.capacity() {
                    break;
                }
                out.push(*a);
                self.outs.pop_front();
            }
            while self.pending.front().is_some_and(|p| p.0 < end) {
                self.pending.pop_front();
            }
            self.pending.retain(|p| p.0 >= end);
            Taken::Scripted
        } else {
            self.underruns.fetch_add(1, Relaxed);
            self.skip_below = end;
            for p in self.pending.iter().filter(|p| p.0 < end) {
                if out.len() == out.capacity() {
                    break;
                }
                let item = match p.2 {
                    ScriptEvent::NoteOn {
                        id,
                        key,
                        velocity,
                        pan,
                        tune,
                    } => ScriptAction::NoteOn {
                        id,
                        key,
                        velocity,
                        tune,
                        volume: 0.0,
                        pan,
                        groups: ALL_GROUPS,
                    },
                    ScriptEvent::NoteOff { id, key, velocity } => {
                        ScriptAction::NoteOff { id, key, velocity }
                    }
                    _ => continue,
                };
                out.push(Stamped { time: p.0, item });
            }
            out.sort_unstable_by_key(|a| a.time);
            self.pending.retain(|p| p.0 >= end);
            self.drain();
            while self.outs.front().is_some_and(|a| a.time < end) {
                self.outs.pop_front();
            }
            Taken::Unscripted
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Budget, script_seed};

    fn host() -> ScriptSpec {
        ScriptSpec {
            factory: crate::testing::factory(),
            language: "test".into(),
            source: "interval=7 delay=100".into(),
            config: HostConfig {
                sample_rate: 48_000.0,
                seed: script_seed(1),
                budget: Budget::default(),
            },
            instrument: None,
        }
    }

    fn on(id: NoteId, key: u8) -> ScriptEvent {
        ScriptEvent::NoteOn {
            id,
            key,
            velocity: 0.8,
            pan: 0.0,
            tune: 0.0,
        }
    }

    #[test]
    fn a_waiting_port_gets_the_scripted_block() {
        let thread = ScriptThread::new();
        let under = Arc::new(AtomicU64::new(0));
        let log = ScriptLog::new();
        let (mut port, mut feed) = link(&thread, ScriptPolicy::Wait, under.clone(), log.clone());
        port.start(host());
        feed.reset(0);
        feed.event(10, on(1, 60));
        feed.horizon(LOOKAHEAD_FRAMES + 256);
        assert!(port.begin());
        port.end_inputs(256);
        let mut out = Vec::with_capacity(64);
        assert_eq!(port.take(0, 256, &mut out), Taken::Scripted);
        assert_eq!(out.len(), 2, "{out:?}");
        assert_eq!(out[1].time, 110);
        assert_eq!(under.load(Relaxed), 0);
        assert!(log.snapshot().0[0].message.contains("harmony"));
    }

    /// More actions than the out ring holds in one go: `covered` must not run ahead of the
    /// actions it promises, or a block is taken empty.
    #[test]
    fn covered_never_runs_ahead_of_the_actions_in_the_ring() {
        for _ in 0..20 {
            let thread = ScriptThread::new();
            let (mut port, mut feed) = link_with(
                &thread,
                ScriptPolicy::Sync,
                Arc::new(AtomicU64::new(0)),
                ScriptLog::new(),
                4,
            );
            port.start(host());
            feed.reset(0);
            for k in 0..12u32 {
                feed.event(k as u64, on(k + 1, 40 + k as u8));
            }
            feed.horizon(LOOKAHEAD_FRAMES + 256);
            port.begin();
            port.end_inputs(256);
            let mut out = Vec::with_capacity(64);
            assert_eq!(port.take(0, 256, &mut out), Taken::Scripted);
            assert_eq!(out.len(), 24, "12 notes and 12 harmonies: {out:?}");
        }
    }

    #[test]
    fn an_engine_that_cannot_be_made_plays_unscripted_and_says_why() {
        let thread = ScriptThread::new();
        let log = ScriptLog::new();
        let mut spec = host();
        spec.factory = Arc::new(|_: &str, _: &str| Err("no luau yet".to_string()));
        let (mut port, mut feed) = link(
            &thread,
            ScriptPolicy::Sync,
            Arc::new(AtomicU64::new(0)),
            log.clone(),
        );
        port.start(spec);
        feed.reset(0);
        feed.event(10, on(1, 60));
        feed.horizon(LOOKAHEAD_FRAMES + 256);
        port.begin();
        port.end_inputs(256);
        let mut out = Vec::with_capacity(64);
        assert_eq!(port.take(0, 256, &mut out), Taken::Scripted);
        assert_eq!(out.len(), 1, "the note alone: {out:?}");
        let (lines, _) = log.snapshot();
        assert!(lines[0].message.contains("no luau yet"), "{lines:?}");
    }

    #[test]
    fn a_starved_live_port_plays_unscripted_and_counts() {
        let thread = ScriptThread::new();
        thread.set_paused(true);
        let under = Arc::new(AtomicU64::new(0));
        let (mut port, mut feed) =
            link(&thread, ScriptPolicy::Live, under.clone(), ScriptLog::new());
        port.start(host());
        feed.reset(0);
        feed.event(10, on(1, 60));
        feed.horizon(LOOKAHEAD_FRAMES + 256);
        port.begin();
        port.end_inputs(256);
        let mut out = Vec::with_capacity(64);
        let t0 = Instant::now();
        assert_eq!(port.take(0, 256, &mut out), Taken::Unscripted);
        assert!(t0.elapsed() < Duration::from_millis(50), "never waits");
        assert_eq!(out.len(), 1, "the note alone, unscripted: {out:?}");
        assert_eq!(under.load(Relaxed), 1);
        // the script catches up; its late actions for the block are dropped
        thread.set_paused(false);
        let t0 = Instant::now();
        // (every input consumed: `covered` can fall again while the worker is part-way through)
        while !(port.ready(512) && port.worker.consumed.load(Acquire) >= port.sent)
            && t0.elapsed() < Duration::from_secs(5)
        {
            std::thread::yield_now();
        }
        out.clear();
        assert_eq!(port.take(256, 512, &mut out), Taken::Scripted);
        assert!(out.is_empty(), "{out:?}");
    }
}
