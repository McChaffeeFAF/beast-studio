# Brief M3b/T6: wiring, the script editor and agent features

**Repo:** `E:\patternhaus`. Work in the worktree `local/wt/m3b-t6`, on branch `m3b/t6-wiring`, with `CARGO_TARGET_DIR=E:\patternhaus\target\wt\m3b-t6`. See AGENTS.md, "Local layout".

T6 runs in **two parts**:
- **Part A (now):** the script editor, the full criterion-1 agent test, and the agent features. It runs alongside T5 (the KSP interpreter, `local/wt/m3b-t5`).
- **Part B (after T5 lands):** KSP `ui_*` widgets mapped onto controls and skins. You will get a message when T5's branch is ready to merge in. **Until then, don't touch `crates/ph-script/src/ksp*` or the KSP fixtures.**

**Read first:**
- `docs/milestones/M3b.md`: owner decision 4 (the editor), acceptance criteria 1, 5 and 8, and the T6 section.
- `AGENTS.md`: the contract log, including the M3b T0–T4 rows.
- `docs/formats/script-host.md`, `docs/formats/luau-api.md`, `docs/formats/haus-skin.md`, `docs/formats/haus-instrument.md` §4.8–§4.9.
- **T3's script work:**
  - `crates/ph-ui/src/sampler_script.rs` (the Script tab: log, errors and latency readout);
  - `sampler.script_set` / `sampler.script_log` in ph-commands;
  - `crates/ph-control/src/sampler_agent_tests.rs`;
  - the Luau examples in `crates/ph-sampler-formats/src/build/examples.rs`.
- **T2's and T4's UI work:** `controls_ui.rs`, `skin_ui.rs`, `widgets.rs`, `theme.rs` (colours must go through the theme; a guard test enforces this). Also the offscreen test setup in `crates/ph-ui/tests/`.

## Part A deliverables

### 1. The script editor (owner decision 4, criterion 5)
The Script tab gains an editor for the instrument's script.

**Editing:**
- A multi-line code editor with **syntax highlighting** for Luau (keywords, strings, numbers, comments, and the host API names from `luau-api.md`).
- Highlighting for KSP too (keywords, `$ % ~ @ !` variables, `on … end on`). Write the KSP highlighter from `docs/formats/ksp.md` only.
- Line numbers.

**Errors on their line:**
- Parse and runtime errors from `sampler.script_log` are marked in the gutter and underlined on their line, with the message on hover.
- The live log stays beside the editor.

**Apply without stopping playback:**
- An "Apply" action (and a shortcut) sends `sampler.script_set`.
- The script restarts as the host contract says, and the transport keeps playing.
- Unapplied edits are clearly marked. They are kept per instrument while the window is open, and they never change the project until applied.

**Undo:**
- One apply is **one undo step**, attributed to the person and shown in History, exactly like an agent's `sampler.script_set`.
- Text editing inside the editor has its own local undo, which is not project history.

**Offscreen UI test (criterion 5):**
1. Open a scripted instrument's editor during playback.
2. Edit a line and apply; the new script runs, and playback did not stop.
3. Introduce an error; it shows on the right line.
4. Undo the apply; the old script is back.

Also test both themes and the highlighter's tokens.

### 2. The full criterion-1 agent test
T3's agent test used the strum script. Criterion 1 asks for more, MCP only:
- **Controls half:** already covered by T2's test. Reuse it or fold it in.
- **Luau half:**
  1. Load a generated native instrument whose Luau script does **legato and humanize, and plays a generated harmony note** (for example a diatonic third or a fifth).
  2. Change one line through `sampler.script_set`, and read `sampler.script_log`.
  3. Write a 16-bar part.
  4. Render. The export must match the offline oracle, and `analyze` must find the harmony the script adds (chords or key analysis shows the added interval).

Add the script as a generated example beside T3's. Make the test stable on all three CI OSes: no wall-clock sleeps, and wait on real conditions.

### 3. Agent features
- An agent can do through MCP everything a person can do in the editor and on the panel: write a script, apply it, read its log and errors (with lines), drive controls, and read the skin.
- Check `list_commands` / `describe_command` coverage for every M3b command: schema and behaviour tests (criterion 8). Fill any gaps.
- Update the MCP server instructions text, if it lists sampler features, so agents learn about scripts, controls and skins.

## Part B deliverables (after T5 lands; you'll be told)

### 4. KSP `ui_*` widgets → controls and skins
- On import, or on `sampler.script_set` with a KSP script, the widgets the script declares become instrument controls, through T5's seam (it returns the declared widgets).
  - Use the kind mapping in script-host.md §8.
  - Names come from the variable names; labels, ranges and defaults come from the declaration and `set_control_par`.
  - Menu items come from `add_menu_item`.
- `on ui_control` fires when those controls move: from the UI, from an agent, or from automation.
- Widgets without a control kind are listed in the import report.
- A KSP script that positions its widgets (`set_control_par` positions, if the spec covers them) gets a generated skin layout with built-in images. Otherwise the generic panel shows them.
- Re-applying a script keeps the values of existing controls with the same name.

Tests: a KSP fixture with widgets imports to controls, those controls drive `on ui_control` live and offline, and they round-trip through save and load.

## Rules
- **Additive, migration-safe and documented.** Contract changes get a row in the AGENTS.md contract log. No golden render may change.
- **Clean room:** write the KSP highlighting and the Part B mapping only from `docs/formats/ksp.md`. Do not read NI's manual or third-party KSP tools.
- **No visible windows** (UI tests are offscreen), and never open the real audio or MIDI device.
- **Build load:** at most 4 compile jobs (`-j 4`), one build at a time, and tests with `--test-threads 2`.
- **Checks:** all of these pass:
  - `cargo fmt`
  - `clippy --workspace --all-targets -D warnings`
  - `test --workspace --no-fail-fast`
  - `cargo xtask check`
  - `cargo xtask notices --check`
  - `cargo deny check`
  - `cargo xtask golden`

  A full workspace test run is required before you report, not only the affected crates.
- **Edits:** never pipe a test's exit status through `grep`. Write multi-line Python edits as script files, not heredocs (heredoc edits have inserted NUL bytes in this repo).
- **Commits:** commit increments with `git commit -s` and a `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` line. Don't merge or push.

## Report back (after Part A, then again after Part B)
- each deliverable, with file paths;
- test counts (total and new), with the full workspace run's result;
- shared files touched;
- anything in M3b.md that is wrong or underspecified;
- the commit list.
