//! The Beast Sampler script host (M3b/T0 contract; Luau in T3 behind the `luau` feature,
//! compiled KSP in T5).
//!
//! A script reacts to an instrument's events (notes, releases, controllers, controls, timers)
//! and answers with actions (play a note, ignore an event, change tune, volume or pan, set a
//! group or zone parameter or a control, log). The full host API for engine authors is
//! `docs/formats/script-host.md`; this crate is its code.
//!
//! # The schedule (M3b contract 1)
//!
//! - **Sample time.** Every event and action is stamped in [`SampleTime`]: frames since the
//!   instrument instance's last reset, at the engine's sample rate.
//! - **One fixed order.** A [`ScriptHost`] runs one [`ScriptEngine`] for one instrument
//!   instance and processes its inputs in a single order: by time; at equal times timers
//!   first (in the order they were set), then events (in the order they arrived). Sequenced
//!   inputs are queued until a *horizon* passes them, so how the input is cut into blocks
//!   never changes what the script sees (tested in `host::tests`).
//! - **Lookahead.** For notes from the song the engine sends events [`LOOKAHEAD_FRAMES`]
//!   ahead of the audio thread; the script thread scripts them early and the audio thread
//!   consumes finished actions, so sequenced material gets no added latency and live output
//!   equals the offline render. Live input (a keyboard) takes the **one-block path**: it is
//!   stamped one block (`max_frames`) after it arrives and played from there
//!   ([`live_latency_frames`]).
//! - **Never wait.** On a real device the audio thread never waits for the script thread. A
//!   block whose actions are not ready is played **unscripted** (its input events as they
//!   came) and counts a **script underrun** ([`link::ScriptPolicy::Live`]). The simulated
//!   device waits ([`link::ScriptPolicy::Wait`], like streaming) and offline renders wait
//!   up to 60 s per block ([`link::ScriptPolicy::Sync`]; past that the block counts as an
//!   underrun), so oracle tests compare equal data and assert zero underruns.
//! - **Budget.** Each callback has a budget of **interrupt points** counted by the engine
//!   ([`Ctx::charge`]; for Luau the interrupt hook's firings), never wall time. A callback
//!   that exceeds it stops at the same point live and offline; its partial output is
//!   dropped, the triggering event plays as if unscripted, and the overrun is logged
//!   ([`Budget`]). The memory cap is the other half of the guard.
//! - **Threading.** Engines are made and live on the script thread ([`ScriptFactory`] is
//!   sent there, never an engine): a Luau state is not `Send`.
//! - **Seed.** Randomness ([`Ctx::random`]) comes from a per-instance stream seeded from the
//!   node's render seed ([`script_seed`]) and reset with the transport, like round robins.
//! - **Sandbox.** Scripts get no file, OS, network or `require` access and a memory cap per
//!   instrument ([`Budget::memory_bytes`]); see `docs/formats/script-host.md` §6.
//!
//! # Crate layout
//!
//! - [`types`]: events, actions, parameters, log lines (all plain data; what crosses to the
//!   audio thread is `Copy`).
//! - [`engine`]: the [`ScriptEngine`] trait engines implement and the [`Ctx`] they act through.
//! - [`host`]: [`ScriptHost`], the deterministic schedule around one engine.
//! - [`link`]: the script thread and the lock-free link between it and the audio thread.
//! - `luau` (feature `luau`): the Luau engine, `LuauEngine`.
//! - [`testing`]: a Rust test engine (harmony note, seeded velocity, one timer) for tests in
//!   any crate. It is not a saved script language.
//!
//! `ph-script` depends on no other `ph-*` crate (DESIGN §2): the sampler converts between
//! these types and its own.

pub mod engine;
pub mod host;
pub mod link;
#[cfg(feature = "luau")]
pub mod luau;
pub mod testing;
pub mod types;

pub use engine::{Budget, Ctx, Overrun, ScriptEngine, ScriptError, ScriptFactory};
pub use host::{HostConfig, ScriptHost};
pub use link::script_busy_nanos;
pub use types::*;

/// How far ahead of the audio thread sequenced events are sent to the script, in frames
/// (85 ms at 48 kHz: 16 blocks of 256, 32 of 128). Fixed in frames, not device blocks, so the
/// block size never changes what the script sees.
pub const LOOKAHEAD_FRAMES: u64 = 4096;

/// The latency live input gets on an instrument with a script: one block. Zero without a
/// script (owner decision 5).
pub fn live_latency_frames(scripted: bool, block_frames: u32) -> u32 {
    if scripted { block_frames } else { 0 }
}

/// The script's random seed for a processor's render seed (`ph_node::ActivateInfo::seed`).
pub fn script_seed(node_seed: u64) -> u64 {
    let mut s = node_seed ^ 0x5C21_95ED_0B5E_7A11;
    splitmix64(&mut s)
}

/// SplitMix64 step.
pub(crate) fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The languages an instrument's script may be saved in (`instrument.toml` `[script]
/// language`). The test engine in [`testing`] is not one of them.
pub const LANGUAGES: &[&str] = &["luau", "ksp"];

/// True when scripts in `language` run in this build: Luau when the crate is built with its
/// `luau` feature (the front ends switch it on; M3b/T3), KSP from M3b/T5. A script that does
/// not run is reported and its instrument plays unscripted, without a link to the script
/// thread.
pub fn runs(language: &str) -> bool {
    language == "luau" && cfg!(feature = "luau")
}

/// The engine for a saved script, in this build (made on the script thread). Luau runs with
/// the `luau` feature; KSP is M3b/T5. The error is the reason, shown in the script log; the
/// instrument then plays unscripted.
pub fn create_engine(language: &str, source: &str) -> Result<Box<dyn ScriptEngine>, String> {
    match language {
        #[cfg(feature = "luau")]
        "luau" => luau::LuauEngine::new(source).map(|e| Box::new(e) as Box<dyn ScriptEngine>),
        #[cfg(not(feature = "luau"))]
        "luau" => {
            let _ = source;
            Err("Luau scripts do not run in this build (it was built without Luau); the instrument plays unscripted".into())
        }
        "ksp" => Err(
            "KSP scripts do not run in this build yet (M3b/T5); the instrument plays unscripted"
                .into(),
        ),
        other => Err(format!("unknown script language {other:?} (luau or ksp)")),
    }
}
