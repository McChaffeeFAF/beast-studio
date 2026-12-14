//! Scripted instruments in the engine (M3b/T0): the script thread, and the **lead** that
//! feeds a scripted channel's sequenced notes to its script ahead of the audio.
//!
//! The engine reaches the script host only through `ph_sampler::script` (DESIGN §2: the
//! engine has no direct dependency on `ph-script`). Unscripted channels never touch this
//! module: their notes take the M3 path unchanged.
//!
//! # The lead
//!
//! A scripted channel's sequenced notes do not go to its sampler as events. Each chunk, the
//! channel's [`Lead`] walks the note stream from where it stopped to
//! [`LOOKAHEAD_FRAMES`] past the chunk's end, sends every note-on and note-off it passes to
//! the script ([`ScriptFeed`]), stamped in **script time** (frames since the instance's last
//! reset, the sampler's clock), then sends a horizon. The script thread runs ahead on that
//! input; the sampler takes the actions due in each block ([`ScriptPort::take`]). Because
//! the lead depends only on the timeline, the clock and the chunk *ends* through the fixed
//! lookahead, never on how frames are split into blocks, live and offline renders feed the
//! script identical input.
//!
//! - **Reset.** An all-notes-off (stop, seek, mode change, count-in) resets the clock to 0
//!   and the script (`reset(0)`); play start resets the script at the current clock (live
//!   input sent while stopped must not make the song's first notes late).
//! - **Loops.** The lead wraps at the loop end as the transport will, releasing its notes
//!   there; at the song's end (offline) it releases them once and sends nothing after.
//! - **Plan swaps.** A swap that keeps the node keeps the lead (it moves with the channel
//!   state) and re-finds its place in the new note stream: notes in the lookahead window it
//!   already passed are not re-sent, so an edit to a scripted channel's notes is heard up to
//!   [`LOOKAHEAD_FRAMES`] later. A swap that rebuilds the node (any instrument or script
//!   edit) starts a new script instance at clock 0.
//! - **The transport jumps under the lead.** In steady play the lead's position at the
//!   chunk's start equals the transport's (both wrap at the same loop end). When they differ
//!   (the loop region moved or was switched while playing, a tempo edit moved the loop
//!   points), notes already sent cannot be taken back, so the channel is cut and restarted
//!   like a seek: an all-notes-off to the sampler and a script reset ([`Lead::diverged`]).
//! - Choke groups do not cut a scripted channel's sequenced notes in T0 (they never reach
//!   the channel's event list); see `docs/formats/script-host.md`.

use crate::cc::CcLaneStream;
use crate::plan::{ACTIVE_CAP, NoteEv};
use crate::stream::StreamPolicy;
use ph_core::ChannelId;
use ph_sampler::script::link::{ScriptFeed, ScriptLog, ScriptPolicy, ScriptThread};
use ph_sampler::script::{LOOKAHEAD_FRAMES, ScriptEvent, ScriptFactory};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

/// Most lead segments remembered (a segment ends at each loop wrap): enough for loops down
/// to `LOOKAHEAD_FRAMES / SEGMENTS` frames; with shorter loops the jump check is skipped.
const SEGMENTS: usize = 64;

/// Ids the lead gives sequenced notes: their own range, so they never meet preview ids
/// (counted from 0) or script-made ids (`SCRIPT_NOTE_BIT`).
const LEAD_ID_BASE: u32 = 0x4000_0000;

/// The script side of one engine (or offline render): the script thread, the underrun
/// counter, the factory, and each scripted channel's log.
pub(crate) struct ScriptCtx {
    pub thread: Arc<ScriptThread>,
    pub policy: ScriptPolicy,
    /// Blocks played unscripted because the script thread was late (`EngineStats`).
    pub underruns: Arc<AtomicU64>,
    /// Makes engines; `None` = [`ph_sampler::script::create_engine`]. Tests install the
    /// Rust test engine.
    pub factory: Option<ScriptFactory>,
    /// The log of each scripted channel's current instance.
    pub logs: Arc<Mutex<BTreeMap<ChannelId, Arc<ScriptLog>>>>,
    /// How long a block waits for the script thread under the waiting policies before it
    /// counts an underrun (`None`: 5 s simulated, 60 s offline). Offline, an underrun is a
    /// render error ([`ScriptCtx::timed_out`]). Tests shorten it.
    pub wait_limit: Option<std::time::Duration>,
}

impl ScriptCtx {
    pub fn new(policy: StreamPolicy) -> Self {
        ScriptCtx {
            thread: Arc::new(ScriptThread::new()),
            policy: match policy {
                StreamPolicy::Live => ScriptPolicy::Live,
                StreamPolicy::Wait => ScriptPolicy::Wait,
                StreamPolicy::Sync => ScriptPolicy::Sync,
            },
            underruns: Arc::new(AtomicU64::new(0)),
            factory: test_factory(),
            logs: Arc::new(Mutex::new(BTreeMap::new())),
            wait_limit: None,
        }
    }

    /// Offline only (the `Sync` policy, where a block waits for its script): the error for a
    /// render in which a script did not answer in time, so the render is never returned with
    /// unscripted blocks in it (M3b/T3).
    pub fn timed_out(&self) -> Option<String> {
        let n = self.underruns.load(std::sync::atomic::Ordering::Relaxed);
        (self.policy == ScriptPolicy::Sync && n > 0).then(|| {
            format!(
                "a script did not answer in time ({n} block(s) waited past the limit); the render is incomplete"
            )
        })
    }

    /// Lists `channel`'s current script instance (a rebuilt node replaces the old one).
    pub fn register(&self, channel: ChannelId, log: Arc<ScriptLog>) {
        let mut g = self.logs.lock().unwrap_or_else(|e| e.into_inner());
        // instances whose node is gone hold the only other reference
        g.retain(|_, l| Arc::strong_count(l) > 1);
        g.insert(channel, log);
    }

    /// The factory a script in `language` runs with, or `None` when it cannot run in this
    /// build (the instrument then plays unscripted, without a link).
    pub fn factory_for(&self, language: &str) -> Option<ScriptFactory> {
        match &self.factory {
            Some(f) => Some(f.clone()),
            None if ph_sampler::script::runs(language) => Some(Arc::new(|l: &str, s: &str| {
                ph_sampler::script::create_engine(l, s)
            })),
            None => None,
        }
    }
}

/// In this crate's tests, scripts run on the Rust test engine
/// (`ph_sampler::script::testing`): a script whose text it reads (`interval=7 delay=100`)
/// runs, anything else reports why it cannot. Never in a real build.
///
/// With the `luau` feature, text the test engine cannot read goes to the real engine of its
/// language instead, so Luau scripts run for real in the same tests (M3b/T3).
#[cfg(test)]
fn test_factory() -> Option<ScriptFactory> {
    let harmony = ph_sampler::script::testing::factory();
    Some(Arc::new(
        move |language: &str, source: &str| match harmony(language, source) {
            Ok(e) => Ok(e),
            Err(_) if ph_sampler::script::runs(language) => {
                ph_sampler::script::create_engine(language, source)
            }
            Err(why) => Err(why),
        },
    ))
}

#[cfg(not(test))]
fn test_factory() -> Option<ScriptFactory> {
    None
}

struct LeadNote {
    id: u32,
    key: u8,
    end: i64,
}

/// One scripted channel's lead (see the module docs). Lives in the channel state, so it
/// moves with the node across plan swaps. Audio thread; never allocates.
pub(crate) struct Lead {
    feed: ScriptFeed,
    /// The instance's log (the engine lists it by channel).
    pub log: Arc<ScriptLog>,
    started: bool,
    ended: bool,
    /// Script time at the current chunk's start (the sampler's clock).
    clock: u64,
    /// Timeline position and script time of the lead's front.
    pos: i64,
    front: u64,
    cursor: usize,
    active: Vec<LeadNote>,
    next_id: u32,
    /// One segment's events, sorted before they are sent.
    batch: Vec<(u64, u8, u8, u32, ScriptEvent)>,
    /// The stretches of script time the lead walked, `(front, pos, len)`, still ahead of or at
    /// the clock: where the lead expects the transport to be.
    segs: Vec<(u64, i64, u64)>,
    /// The next segment first sends each controller lane's value in force (play start,
    /// resync, loop wrap), as the sampler's own lane chase does.
    chase: bool,
}

impl Lead {
    pub fn new(feed: ScriptFeed, log: Arc<ScriptLog>) -> Self {
        Lead {
            feed,
            log,
            started: false,
            ended: false,
            clock: 0,
            pos: 0,
            front: 0,
            cursor: 0,
            active: Vec::with_capacity(ACTIVE_CAP),
            next_id: 0,
            batch: Vec::with_capacity(4 * ACTIVE_CAP),
            segs: Vec::with_capacity(SEGMENTS),
            chase: false,
        }
    }

    /// A controller that moved live (a keyboard's knob, bend or pressure) at the chunk's
    /// start: the script hears it on the one-block path (M3b/T3). `controller` as
    /// [`ScriptEvent::Controller`].
    pub fn live_controller(&mut self, controller: u8, value: f32) {
        if self.started {
            self.feed
                .live(self.clock, ScriptEvent::Controller { controller, value });
        }
    }

    /// True when the transport's chunk start `a` is not where the lead walked for this
    /// clock: the transport jumped (see the module docs). The caller then cuts the channel
    /// (all-notes-off to the sampler, [`Lead::all_off`]).
    pub fn diverged(&self, a: i64) -> bool {
        if !self.started {
            return false;
        }
        let c = self.clock;
        self.segs
            .iter()
            .rev()
            .find(|s| s.0 <= c && c < s.0 + s.2)
            .is_some_and(|s| s.1 + (c - s.0) as i64 != a)
    }

    /// The channel got an all-notes-off this chunk: the sampler's clock restarts at 0.
    pub fn all_off(&mut self) {
        self.clock = 0;
        self.started = false;
        self.active.clear();
        self.segs.clear();
        self.feed.reset(0);
    }

    /// Feeds the chunk `[a, a + n)` and the lookahead after it. `resync`: the note stream
    /// may have changed (a plan swap, play start). Without controller lanes (tests).
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn chunk(
        &mut self,
        stream: &[NoteEv],
        a: i64,
        n: u64,
        playing: bool,
        resync: bool,
        looping: Option<(i64, i64)>,
        end: Option<i64>,
    ) {
        self.chunk_with_lanes(stream, &[], a, n, playing, resync, looping, end);
    }

    /// [`Lead::chunk`] that also walks the channel's controller lanes (M3b/T3): their events
    /// reach the script's controller callback ahead, like notes, in the engine's event order
    /// (note-offs, then controllers, then note-ons at one time). Observed only: the sampler
    /// still applies the lanes itself.
    #[allow(clippy::too_many_arguments)]
    pub fn chunk_with_lanes(
        &mut self,
        stream: &[NoteEv],
        lanes: &[CcLaneStream],
        a: i64,
        n: u64,
        playing: bool,
        resync: bool,
        looping: Option<(i64, i64)>,
        end: Option<i64>,
    ) {
        if playing {
            if !self.started {
                self.started = true;
                self.ended = false;
                self.active.clear();
                self.segs.clear();
                self.feed.reset(self.clock);
                self.pos = a;
                self.front = self.clock;
                self.cursor = stream.partition_point(|e| e.start < a);
                self.chase = true;
            } else if resync {
                self.cursor = stream.partition_point(|e| e.start < self.pos);
                self.chase = true;
            }
            let target = self.clock + n + LOOKAHEAD_FRAMES;
            self.advance(stream, lanes, target, looping, end);
            self.feed.horizon(target);
        }
        self.clock += n;
    }

    fn release_all(&mut self) {
        for k in 0..self.active.len() {
            let n = &self.active[k];
            self.batch.push((
                self.front,
                0,
                n.key,
                n.id,
                ScriptEvent::NoteOff {
                    id: n.id,
                    key: n.key,
                    velocity: 0.0,
                },
            ));
        }
        self.active.clear();
        self.flush();
    }

    fn flush(&mut self) {
        // the engine's event order: note-offs before note-ons at the same time, then key
        self.batch.sort_unstable_by_key(|b| (b.0, b.1, b.2, b.3));
        for b in self.batch.drain(..) {
            self.feed.event(b.0, b.4);
        }
    }

    fn advance(
        &mut self,
        stream: &[NoteEv],
        lanes: &[CcLaneStream],
        target: u64,
        looping: Option<(i64, i64)>,
        end: Option<i64>,
    ) {
        while self.front < target {
            if let Some((s, e)) = looping
                && e > s
                && self.pos >= e
            {
                self.release_all();
                self.pos = s;
                self.cursor = stream.partition_point(|x| x.start < s);
                self.chase = true;
            }
            if let Some(x) = end
                && self.pos >= x
                && !self.ended
            {
                self.ended = true;
                self.release_all();
            }
            let mut seg = self.pos + (target - self.front) as i64;
            if let Some((s, e)) = looping
                && e > s
            {
                seg = seg.min(e);
            }
            if let Some(x) = end
                && self.pos < x
            {
                seg = seg.min(x);
            }
            // note-ons in [pos, seg)
            while self.cursor < stream.len() && stream[self.cursor].start < seg {
                let e = stream[self.cursor];
                self.cursor += 1;
                if e.start < self.pos || end.is_some_and(|x| e.start >= x) {
                    continue;
                }
                if self.active.len() >= self.active.capacity()
                    || self.batch.len() + 2 > self.batch.capacity()
                {
                    continue;
                }
                let id = LEAD_ID_BASE | (self.next_id & (LEAD_ID_BASE - 1));
                self.next_id = self.next_id.wrapping_add(1);
                let t = self.front + (e.start - self.pos) as u64;
                self.batch.push((
                    t,
                    2,
                    e.key,
                    id,
                    ScriptEvent::NoteOn {
                        id,
                        key: e.key,
                        velocity: e.velocity,
                        pan: e.pan,
                        tune: e.fine_pitch / 100.0,
                    },
                ));
                self.active.push(LeadNote {
                    id,
                    key: e.key,
                    end: e.end,
                });
            }
            self.lanes(lanes, seg, end);
            // note-offs in [pos, seg) (the engine releases a note when its end < chunk end)
            let mut k = 0;
            while k < self.active.len() {
                if self.active[k].end < seg && self.batch.len() < self.batch.capacity() {
                    let n = self.active.swap_remove(k);
                    let t = self.front + (n.end - self.pos).max(0) as u64;
                    self.batch.push((
                        t,
                        0,
                        n.key,
                        n.id,
                        ScriptEvent::NoteOff {
                            id: n.id,
                            key: n.key,
                            velocity: 0.0,
                        },
                    ));
                } else {
                    k += 1;
                }
            }
            self.flush();
            let len = (seg - self.pos) as u64;
            let clock = self.clock;
            self.segs.retain(|s| s.0 + s.2 > clock);
            if len > 0 && self.segs.len() < self.segs.capacity() {
                self.segs.push((self.front, self.pos, len));
            }
            self.front += len;
            self.pos = seg;
        }
    }

    /// Controller lane events in `[pos, seg)` (and the chase first, when due) into the batch.
    /// Stateless like the sampler's lane scheduling: a binary search per lane.
    fn lanes(&mut self, lanes: &[CcLaneStream], seg: i64, end: Option<i64>) {
        let chase = std::mem::take(&mut self.chase);
        // controllers never crowd out notes
        let room = self.batch.capacity() / 2;
        for lane in lanes {
            let controller = match lane.controller {
                ph_core::Controller::Cc(n) => n & 127,
                ph_core::Controller::PitchBend => ph_sampler::script::CONTROLLER_PITCH_BEND,
            };
            let ev = &lane.events[..];
            let lo = ev.partition_point(|e| e.sample < self.pos);
            let push = |b: &mut Vec<_>, t: u64, value: f32| {
                if b.len() < room {
                    b.push((
                        t,
                        1,
                        controller,
                        0,
                        ScriptEvent::Controller { controller, value },
                    ));
                }
            };
            if chase && lo > 0 && ev.get(lo).is_none_or(|e| e.sample != self.pos) {
                push(&mut self.batch, self.front, ev[lo - 1].value);
            }
            for e in &ev[lo..] {
                if e.sample >= seg || end.is_some_and(|x| e.sample >= x) {
                    break;
                }
                push(
                    &mut self.batch,
                    self.front + (e.sample - self.pos) as u64,
                    e.value,
                );
            }
        }
    }
}
