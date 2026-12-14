# Brief M3b/T0: Contracts for controls, scripts and skins

**Repo:** `E:\patternhaus`. Work in the worktree `local/wt/m3b-t0` on branch `m3b/t0-contracts`, with `CARGO_TARGET_DIR` set to `E:\patternhaus\target\wt\m3b-t0`. See AGENTS.md "Local layout".

**Read first:**
- `docs/milestones/M3b.md`: all of it. The owner's decisions and the five contracts are the spec for this track.
- `AGENTS.md`: the contract log and the local layout.
- `docs/DESIGN.md` §2 (layers), §3 (model, commands, undo), §4 (engine, real-time rules) and §8 (scripting, KSP, skins).
- `crates/ph-core` (the `sampler` module, `HausInstrument`, `extra`, `ObjectPath`, `Edit`, automation and controller lanes).
- `crates/ph-sampler` (the instrument plan, voices, the seeded RNG).
- `crates/ph-engine` (plan swaps, the offline render oracle, underrun counting).
- `crates/ph-commands` (registry, the `sampler.*` family, `get_state` views).
- `crates/ph-formats/src/instrument.rs` and `docs/formats/haus-instrument.md` (`ui/` and `scripts/` are reserved).
- The `LAYERS` table in `xtask/src/main.rs`: `ph-script` is already reserved, with no dependencies, and `ph-sampler` may depend on it.

**Goal:** fix the shapes every later M3b track builds on, so phases B–D can run in parallel without colliding. T0 defines types, invariants, patches, migrations, interfaces and stubs, and tests them. The Luau VM, the KSP interpreter, the skin renderer and the script editor belong to later tracks. **Add no Luau or mlua dependency in T0.** A separate spike (T1a) is deciding that.

## Contracts to define

### 1. Determinism: the script schedule (M3b contract 1)
This is the most important contract. Read M3b.md contract 1 closely.
- **`ph-script` crate:** create it, in its reserved `LAYERS` slot.
  - It defines the script-facing event and action types. Events: note on and off, release, controller, control changed, timer. Actions: play a note, ignore an event, change tune, volume or pan of an event or voice, set a group or zone parameter, set a control, log. Every event and action is stamped in sample time.
  - A `ScriptEngine` trait, which Luau (T3) and compiled KSP (T5) will implement. A `ScriptHost` runs one engine per instrument instance.
  - An **instruction budget** per callback, counted by the engine, never wall time. A deterministic overrun outcome: stop the callback, drop its partial output, log it.
  - A per-render seed for randomness, a memory cap, and sandbox rules, documented. Scripts get no file, OS, network or `require` access.
- **The lookahead scheme:**
  - the script thread runs ahead of the audio thread by a fixed number of blocks for sequenced events;
  - live input takes the one-block path (owner decision 5);
  - when the lookahead runs out live, the audio thread never waits: it plays the events unscripted for that block and counts a **script underrun**.
  - Decide where the counter lives (engine stats, `get_state`), and record the choice.
- **Prove it with a Rust test engine.** Write a `ScriptEngine` implemented in Rust for tests only. It adds a harmony note a fixed interval above each note, uses seeded randomness for velocity, and uses one timer. Wire it through `ph-sampler`, and show with the existing oracle machinery that a scripted instrument's live render is **bit-identical** to the offline render.
  - Add a test that forces a budget overrun and shows it is identical live and offline.
  - Add a test that starves the script thread and shows the audio thread does not wait and the underrun is counted.
- **The added latency:** expose the live-input latency (one block when a script is present, zero otherwise) where the UI and `get_state` can read it (decision 5).

### 2. Instrument controls (M3b contract 2)
- **Model** in `ph-core`: a control has a stable id, a kind (knob, slider, menu, button, switch, label), a range and default, a display (unit, steps, menu labels), and bindings. A binding targets a group or zone parameter, a script variable, or both.
  - Add the `ObjectPath` variants, `Edit` helpers and patch inversion.
  - Extend the property tests: random interleaved edits and per-author undo.
- **Automation:** controls are automation and controller-lane targets.
- **Commands:** a `sampler.control_*` family (add, set, bind, remove), registered with schemas and behaviour tests. Implement the commands that only touch the model.
- **`get_state { view: controls }`:** the shape, filled for model data.
- **Engine:** a minimal real path from a control bound to group volume through to the rendered output, with an oracle test. Other bindings may be stubs for T2.

### 3. Script host API (M3b contract 3)
- **Commands:** register `sampler.script_set` and `sampler.script_log` with schemas.
  - `script_set` changes the instrument's script text as one undo step, attributed to its author.
  - `script_log` reads errors and log lines.
  - The execution itself is a stub until T3. The UI script editor (T6) will call the same command.
- Document the host API for T3 and T5 in `docs/formats/script-host.md`: callbacks, actions, units, budget, seed, sandbox.

### 4. Native format (M3b contract 4)
- **`scripts/` and `ui/` change from reserved to used.**
  - Script files plus a manifest in `instrument.toml` (language `luau` or `ksp`, file name).
  - `ui/` is kept opaque: T4 owns the skin layout format. T0 only loads it, saves it and keeps it.
  - Controls are saved in `instrument.toml`.
- **Bump the instrument format version** and add a migration. Version-1 instruments load unchanged and render identically, checked with a test.
- **Projects:** if the project format changes, bump `format_version`, add its migration, and check that the M1–M3 golden projects load unchanged.
- **Docs:** update `docs/formats/haus-instrument.md`.

### 5. KSP text source (M3b contract 5)
- Importers keep KSP text in `HausInstrument::extra` under `ksp.script`, as an `ImportNoteKind::Kept` note.
- Define how an instrument with kept KSP text becomes an instrument with a `ksp` script, and how a protected or encrypted script is represented: a plain "protected, does not run" note, never unlocked.
- Show it with the test importer behind the importer hook (`importer_hook.rs`).

### 6. Model fields for owner decision 2
Model only. The engine is T2/T3's job.
- **CC-triggered zones:** a trigger on a controller range (SFZ `on_loccN`/`on_hiccN`, DecentSampler `onLoCCN`/`onHiCCN`).
- **Triggers:** the `first` and `legato` triggers.
- **Volume route:** a linear-gain modulation target (`amplitude_onccN`).
- Importers may start filling these fields only where it costs nothing. Otherwise leave a note for T2.

## Rules
- **Additive, migration-safe and documented.** Every contract change gets a row in the AGENTS.md contract log. M1–M3 behaviour and golden renders must not change.
- **Clean room:** don't read any third-party KSP, Luau-binding or sampler-format code. T0 doesn't need it.
- **No visible windows**, and never open the real audio or MIDI device.
- **Build load:** at most 4 compile jobs (`-j 4`), one build at a time, tests with `--test-threads 2`.
- **Checks:** `cargo fmt`, `clippy --workspace --all-targets -D warnings`, `test --workspace --no-fail-fast`, `cargo xtask check`, `cargo xtask notices --check` and `cargo deny check` all pass.
- **Commits:** commit increments as you go, with `git commit -s` and a `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` line. Don't merge or push.

## Report back
- each contract, with file paths;
- the choices later tracks must know: event and action types, units, the lookahead size, the budget numbers, the seeding rule, where the underrun counter lives, the control id rules;
- the migration result and test counts (total and new);
- anything in M3b.md you think is wrong or underspecified;
- the commit list.
