# Brief M3b/T3: The Luau script engine

**Repo:** `E:\patternhaus`. Work in the worktree `local/wt/m3b-t3` on branch `m3b/t3-luau`, with `CARGO_TARGET_DIR=E:\patternhaus\target\wt\m3b-t3`. See AGENTS.md "Local layout".

**Read first:**
- `docs/milestones/M3b.md`: all of it, especially contract 1, contract 3 and the owner's decisions 2, 4 and 5.
- `docs/formats/script-host.md`: the contract you implement. All of it.
- `docs/formats/m3b-dependencies.md`: the Luau spike's findings and its eight **conditions**, which are binding for this track. The spike code is on branch `m3b/t1a-luau-spike` (`tools/luau-spike`). You may read it and reuse its ideas. It was never merged.
- `AGENTS.md`: the contract log, including the M3b/T0 rows.
- **T0's work:**
  - `crates/ph-script` (the `ScriptEngine` trait, the host, the factory-on-the-script-thread rule, and the Rust test engine);
  - `crates/ph-engine/src/script.rs` (the lead, 4096 frames, underruns);
  - `crates/ph-engine/src/tests/m3b_scripts.rs`;
  - `crates/ph-commands` (`sampler.script_set` and `sampler.script_log`).

**Another agent (T2) is building instrument controls at the same time.** It owns:
- binding targets and the amplitude route in `ph-sampler`;
- the DecentSampler `<ui>` import;
- controls in the generic sampler panel.

Stay out of those. If you must touch a shared file, keep your change small and self-contained, and name it in your report.

## Deliverables

### 1. The Luau engine in `ph-script`
- Add `mlua` exactly as condition 1 says (`luau` feature, no `send`), and implement `ScriptEngine` for Luau through T0's factory, so the state is created on the script thread and lives there.
- Apply conditions 2–6:
  - the globals to remove and the seeded `math.random`;
  - text-only loading;
  - the interrupt-point budget with a sticky over-budget error that `pcall` cannot swallow;
  - pin the Luau version and the compiler optimisation level, and record both;
  - a per-instrument memory limit;
  - document the `pairs` order.
- **A test that pins the exact global names**, so an upgrade that adds one fails until someone reviews it, as the spike did.
- **The Luau API:** callbacks and actions exactly as `script-host.md` defines them.
  - Callbacks: init, note, release, controller, control changed, timer.
  - Actions: play note, ignore, tune, volume, pan, group and zone parameters, set control, timers, log.
  - Write the API reference for script authors in `docs/formats/luau-api.md`, with short examples you write yourself.
- **Errors:** a script error (syntax or runtime) never stops playback. The instrument plays unscripted, and the error, with its line number, goes to `sampler.script_log`.

### 2. Determinism with a real Luau script
Re-run T0's determinism proofs with Luau scripts in place of the Rust test engine:
- live render bit-identical to offline across block sizes;
- a mid-song edit, loops, seeded randomness and timers;
- a budget overrun dropped identically live and offline;
- a runaway endless loop and a runaway allocation each stopped without stopping playback;
- starvation counted, and the audio thread never waits.

Add the sandbox tests from M3b acceptance criterion 3: tries at files, the OS, the network, `require`, bytecode and other instruments, each getting a plain error.

Also, T0 noted that offline renders wait up to 60 s per block for the script. Make a timeout there a **render error**, not a silent underrun.

### 3. Example scripts and the agent path
Ship three small native example instruments with Luau scripts, generated, as test fixtures and factory examples: legato with glide, humanize (seeded timing and velocity), and strum or chord.

Add an MCP-level test: an agent loads one, changes a line with `sampler.script_set`, reads `sampler.script_log`, writes a 16-bar part, and the render matches the oracle and contains the generated notes. This is the Luau half of M3b acceptance criterion 1.

### 4. CC-triggered zones and the `first`/`legato` triggers (owner decision 2)
Make T0's model fields play in `ph-sampler`:
- `Zone.cc_trigger` (SFZ `on_loccN`/`on_hiccN`, DecentSampler `onLoCCN`/`onHiCCN`);
- `ZoneTrigger::First` and `ZoneTrigger::Legato`.

Remove their "not played yet" warnings, fill the importers where they read these, and add fixtures and oracle tests. Update the parity rows in `docs/parity/haus-sampler.md`.

### 5. The script panel and the latency readout
In `ph-ui`, add the instrument's script panel and the latency readout (owner decision 5). The full editor with syntax highlighting is T6, later.

The panel shows:
- the script's language and file;
- errors on their line;
- the live log;
- the underrun count;
- the added live latency, next to the instrument (for example "+5.3 ms live, scripted").

Add offscreen UI tests.

### 6. Performance
Measure the M3 reference project plus a 64-voice instrument running a realistic Luau script against the 30% DSP budget (M3b criterion 7), using `cargo xtask perf` or its bench. Report the script thread's own load separately. Don't change `perf/baseline-7800x3d.json`.

## Rules
- **Additive, migration-safe and documented.** Contract changes get a row in the AGENTS.md contract log. M1–M3 golden renders must not change.
- **`ph-engine` must not depend on `ph-script` directly.** Keep the Miri and loom jobs unaffected.
- **Clean room:** no third-party Luau-binding or KSP code beyond `mlua` itself as a dependency.
- **No visible windows** (UI tests are offscreen), and never open the real audio or MIDI device.
- **Build load:** at most 4 compile jobs (`-j 4`), one build at a time, tests with `--test-threads 2`.
- **Checks:** `cargo fmt`, `clippy --workspace --all-targets -D warnings`, `test --workspace --no-fail-fast`, `cargo xtask check`, `cargo xtask notices --check` (regenerate the notices for the new crates) and `cargo deny check` all pass.
- **Edits:** never pipe a test's exit status through `grep`. Write multi-line Python edits as script files, not heredocs.
- **Commits:** commit increments with `git commit -s` and a `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` line. Don't merge or push.

## Report back
- each deliverable, with file paths;
- the pinned Luau version and optimisation level;
- the budget and memory numbers you settled on, and why;
- the perf figures;
- the parity rows changed;
- test counts (total and new);
- the shared files you touched;
- anything in M3b.md or `script-host.md` that is wrong or underspecified;
- the commit list.
