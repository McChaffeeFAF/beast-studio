# Brief M3b/T2: Instrument controls

**Repo:** `E:\patternhaus`. Work in the worktree `local/wt/m3b-t2` on branch `m3b/t2-controls`, with `CARGO_TARGET_DIR=E:\patternhaus\target\wt\m3b-t2`. See AGENTS.md "Local layout".

**Read first:**
- `docs/milestones/M3b.md`: all of it, especially contract 2 and the owner's decision 2.
- `AGENTS.md`: the contract log, including the M3b/T0 rows.
- `docs/formats/script-host.md` §8 (controls and KSP widgets) and `docs/formats/haus-instrument.md` (v2: `[[control]]`).
- **T0's controls work:**
  - `crates/ph-core/src/sampler.rs` (controls, bindings, decision-2 fields), `path.rs`, `patch.rs`, `automation.rs`;
  - `crates/ph-commands/src/builtin/sampler_controls.rs`;
  - the group-gain binding path in `ph-sampler`, and its oracle tests.
- **The DecentSampler importer** (`crates/ph-sampler-formats/src/dspreset`) and `docs/parity/haus-sampler.md` rows F-DS-09 and F-DS-11 (`<ui>` and `<cc>` bindings, kept today as `extra["dspreset.ui"]`).
- **`crates/ph-ui`:** `sampler_ui.rs`, `sampler_map.rs`, `mapping_sampler.rs`, `automation.rs`, and the knob, slider and menu widgets the app already draws (`paint.rs`, `panels/`).

**Another agent (T3) is building the Luau script engine at the same time.** It owns:
- `crates/ph-script`;
- the CC-triggered zones and the `first`/`legato` triggers in `ph-sampler`;
- a script panel in `ph-ui`.

Stay out of those. If you must touch a shared file (for example `ph-sampler`'s plan or `sampler_ui.rs`), keep your change small and self-contained, and name it in your report so the merge is easy.

## Deliverables

### 1. Every binding target plays
T0 proved a control bound to a group's `gain`. Extend this to every parameter target the model allows, each with an oracle test (live equals offline, automation and a CC lane):
- **Group:** volume, pan, tune and fine, the filter cutoff and resonance, the amp and filter envelope times and levels, the LFO rate and depth, and the effect parameters in a group's chain.
- **Zone:** volume, pan, tune and fine.

Bindings with a range and curve map the control's value onto the target's range. Document the mapping in `haus-instrument.md`.

### 2. The amplitude route (owner decision 2)
Make `ModTarget::Amplitude` play: a linear-gain modulation route, as used by SFZ `amplitude_onccN`.
- Wire the SFZ importer's `amplitude_onccN` (and DecentSampler's equivalent, if it has one) to it, and remove the "left out of the sound" warning.
- A control bound to volume uses this route where that is the natural fit. Explain the overlap with the group-gain binding in your report, and pick one consistent rule.

### 3. DecentSampler `<ui>` becomes controls (closes F-DS-11)
On import, turn the kept `<ui>` data into controls:
- knobs, sliders, menus and buttons, with labels, ranges, defaults and their bindings to parameters;
- `<cc>` bindings become controller-lane routes on those controls.

Keep the raw `<ui>` data in `extra` as well, because T4 draws it as a skin later. Update the parity rows and fixtures. The import report lists any binding that has no target.

### 4. Controls in the generic panel
- The sampler's generic panel (the one an instrument without a skin shows) lists its controls with the app's own knob, slider, menu and button widgets, in both themes.
- Moving one is an undoable edit, attributed to the person.
- Right-click on a control gives the usual automation and lane menu.
- Add offscreen UI tests (`ph-ui` tests, the `render!` guard) for:
  - drawing the controls;
  - dragging a knob, with undo;
  - a menu.

### 5. Agent features
- `get_state { view: controls }` is complete: every control, its value, its bindings, and whether it is automated.
- The `sampler.control_*` commands cover what the UI does.
- Add one MCP-level test: an agent reads the controls of an imported DecentSampler instrument, sets one, automates another over 8 bars, and the render matches the oracle. This is the controls half of M3b acceptance criterion 1.

## Rules
- **Additive, migration-safe and documented.** Contract changes get a row in the AGENTS.md contract log. M1–M3 golden renders must not change.
- **Clean room:** don't read any third-party sampler or DecentSampler code. Use the public format documentation already cited in `docs/formats/`.
- **No visible windows** (UI tests are offscreen), and never open the real audio or MIDI device.
- **Build load:** at most 4 compile jobs (`-j 4`), one build at a time, tests with `--test-threads 2`.
- **Checks:** `cargo fmt`, `clippy --workspace --all-targets -D warnings`, `test --workspace --no-fail-fast`, `cargo xtask check`, `cargo xtask notices --check` and `cargo deny check` all pass.
- **Edits:** never pipe a test's exit status through `grep`. Write multi-line Python edits as script files, not heredocs (heredoc edits have inserted NUL bytes in this repo).
- **Commits:** commit increments with `git commit -s` and a `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` line. Don't merge or push.

## Report back
- each deliverable, with file paths;
- the binding mapping rule and the amplitude-vs-gain rule;
- the parity rows changed;
- test counts (total and new);
- the shared files you touched;
- anything in M3b.md that is wrong or underspecified;
- the commit list.
