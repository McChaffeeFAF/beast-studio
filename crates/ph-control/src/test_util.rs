//! Shared helpers for the Studio-backed tests (M3b/T7).
//!
//! A command returns once the session has committed it, but two things trail it:
//! - [`Studio::project`] (and `StudioHandle::project`) is the snapshot the engine was given,
//!   published on the bridge thread a moment after the commit;
//! - the engine, and the script thread behind it, run that snapshot later still.
//!
//! So a test never reads either straight after a command:
//! - for the committed model it reads [`committed`] (the session's own snapshot, current
//!   when the command returns: no wait at all);
//! - for the engine's or the scripts' state it waits on a real condition with
//!   [`wait_for`] (or [`settled`], the engine running the session's project), each with a
//!   bounded deadline.
//!
//! `ph-cli`'s `e2e_connect` keeps its own async `wait_for` (it polls a socket from tokio),
//! and `ph-ui`'s tests wait through their harness (`settle`, pumping frames), so both stay
//! where they are.

use crate::Studio;
use ph_core::Project;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long any wait may take before the test fails. Generous: a loaded machine (other
/// builds, CI runners) delays the session, bridge and script threads.
pub(crate) const DEADLINE: Duration = Duration::from_secs(20);

/// Polls `cond` until it holds; fails the test naming `what` after [`DEADLINE`].
pub(crate) fn wait_for(what: &str, mut cond: impl FnMut() -> bool) {
    let t = Instant::now();
    while !cond() {
        assert!(t.elapsed() < DEADLINE, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The committed project: the session's snapshot, which already holds every command that
/// has returned. Use it instead of `s.project()` whenever a test checks the model.
pub(crate) fn committed(s: &Studio) -> Arc<Project> {
    s.session.project().expect("the session is running")
}

/// Waits until the engine runs the session's current project and the script thread has
/// made every script instance in it; returns that project. After it, the engine's state
/// (warnings, plugins, script instances) reflects every command that has returned.
pub(crate) fn settled(s: &Studio) -> Arc<Project> {
    let p = committed(s);
    assert!(
        s.engine.settle_scripts(&p, DEADLINE),
        "timed out: the engine never ran the session's project"
    );
    p
}
