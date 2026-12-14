//! A script engine written in Rust, for tests in any crate (M3b/T0). It is not a saved
//! language: tests install it through a [`ScriptFactory`] override.
//!
//! [`HarmonyEngine`] plays, for every note, a harmony note `interval` semitones up,
//! `delay` frames later (one timer per note), with a velocity scaled by a seeded random
//! factor in 0.5..1.0. The harmony is a child of the note: it ends with it. Optional knobs
//! force failures: `burn_key` runs that key's note callback past any budget, `memory`
//! reports that many bytes in use.

use crate::engine::{Ctx, ScriptEngine, ScriptError, ScriptFactory};
use crate::types::*;
use std::collections::HashMap;
use std::sync::Arc;

pub struct HarmonyEngine {
    pub interval: i32,
    /// Frames between a note and its harmony.
    pub delay: u64,
    /// Notes of this key loop until their budget runs out.
    pub burn_key: Option<u8>,
    /// Bytes [`ScriptEngine::memory_used`] reports.
    pub memory: usize,
    waiting: HashMap<u64, (NoteId, u8, f32)>,
    next_token: u64,
}

impl HarmonyEngine {
    pub fn new(interval: i32, delay: u64) -> Self {
        HarmonyEngine {
            interval,
            delay,
            burn_key: None,
            memory: 0,
            waiting: HashMap::new(),
            next_token: 0,
        }
    }

    /// Reads settings from script text: whitespace-separated `name=value` pairs among
    /// `interval`, `delay`, `burn`, `memory` (`interval=7 delay=480 burn=72`). Unknown words
    /// are errors, with their line.
    pub fn from_source(source: &str) -> Result<Self, String> {
        let mut e = HarmonyEngine::new(7, 0);
        for (n, line) in source.lines().enumerate() {
            for word in line.split_whitespace() {
                if word.starts_with("--") {
                    break;
                }
                let bad = || format!("line {}: cannot read {word:?}", n + 1);
                let (k, v) = word.split_once('=').ok_or_else(bad)?;
                match k {
                    "interval" => e.interval = v.parse().map_err(|_| bad())?,
                    "delay" => e.delay = v.parse().map_err(|_| bad())?,
                    "burn" => e.burn_key = Some(v.parse().map_err(|_| bad())?),
                    "memory" => e.memory = v.parse().map_err(|_| bad())?,
                    _ => return Err(bad()),
                }
            }
        }
        Ok(e)
    }
}

/// A factory that builds a [`HarmonyEngine`] from any script's text
/// ([`HarmonyEngine::from_source`]), whatever its language.
pub fn factory() -> ScriptFactory {
    Arc::new(|_language: &str, source: &str| {
        HarmonyEngine::from_source(source).map(|e| Box::new(e) as Box<dyn ScriptEngine>)
    })
}

impl ScriptEngine for HarmonyEngine {
    fn language(&self) -> &str {
        "test"
    }

    fn init(&mut self, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        ctx.charge(1)?;
        ctx.log(
            LogLevel::Info,
            Some(1),
            format!("harmony {:+} after {} frames", self.interval, self.delay),
        );
        Ok(())
    }

    fn on_event(&mut self, event: &ScriptEvent, ctx: &mut Ctx<'_>) -> Result<(), ScriptError> {
        ctx.charge(10)?;
        match *event {
            ScriptEvent::NoteOn {
                id, key, velocity, ..
            } => {
                if self.burn_key == Some(key) {
                    loop {
                        ctx.charge(1000)?;
                    }
                }
                let token = self.next_token;
                self.next_token += 1;
                self.waiting.insert(token, (id, key, velocity));
                ctx.set_timer(self.delay, token);
            }
            ScriptEvent::Timer { token } => {
                if let Some((parent, key, velocity)) = self.waiting.remove(&token) {
                    let k = key as i32 + self.interval;
                    if (0..=127).contains(&k) {
                        let v = velocity * (0.5 + 0.5 * ctx.random() as f32);
                        ctx.play_note(k as u8, v, None, Some(parent));
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.waiting.clear();
    }

    fn memory_used(&self) -> usize {
        self.memory
    }
}
