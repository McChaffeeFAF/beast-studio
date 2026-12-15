# Milestone 3b: Scripts, controls and skins

Status: **built, in review (M3b/T7, 2026-12-15).** T0-T6 are done; the acceptance evidence is at the end ("Acceptance evidence (M3b/T7)"). The tag `v0.4.0-m3b` waits for the owner's OK. Approved 2026-12-14. The plan implements DESIGN.md as decided: §8 (scripting, the KSP compatibility layer, declarative skins), plus the parts of §4, §5 and §9 that they touch. These three items were moved out of M3 into M3b (M3.md, decision 1). The 96% weekly usage stop still applies.

**Standing rules carried over:**
- At most two local agents at a time.
- At most 4 compile jobs.
- Tests run with `--test-threads 2`.
- Agents never open visible windows; UI checks are offscreen.
- No tag without the owner's OK.
- Kontakt stays private: nothing is decrypted or bypassed.

## Owner decisions

All answered by the owner on 2026-12-14.

1. **The tag:** `v0.4.0-m3b` (owner, 2026-12-14).
2. **Known gaps from M3 (owner, 2026-12-14):** three join M3b, because they share the event and control paths that scripts and controls use: CC-triggered regions (`on_loccN`, `onLoCCN`), the `first`/`legato` triggers, and `amplitude_onccN` (a linear-gain modulation route, which controls bound to volume need). The rest of "Known gaps (after M3)" stays later unless a library the owner uses needs it.
3. **KSP in M3b or split out (owner, 2026-12-14):** KSP stays in M3b with a **named subset** (below). If usage runs tight, KSP moves to its own milestone (M3c) and M3b closes with controls, Luau and skins.
4. **Who writes Luau scripts (owner, 2026-12-14):**
   - Scripts are files inside an instrument (`scripts/`), and agents may write them through a command (`sampler.script_set`), sandboxed.
   - **People get a script editor in the UI** (owner addition). It has syntax highlighting, errors shown on their line, the script log, and apply without stopping playback. One edit from the editor is one undo step, like an agent's `sampler.script_set`, and both show in History.
5. **Live MIDI latency with a script (owner, 2026-12-14):** a scripted instrument played live from a keyboard adds one audio block (about 5 ms at 256 samples, 2.7 ms at 128, at 48 kHz). Sequenced notes and unscripted instruments add none. The added latency is shown next to the instrument.

## Goal

A person in the UI, or an agent through MCP alone, can play instruments that are **more than zones**:
- **Instrument controls.** An instrument exposes named controls (knobs, sliders, menus, buttons) bound to its parameters. Agents read and drive them through `get_state` and commands, and they can be automated like any other parameter.
- **Native Luau scripts.** Scripts react to notes, releases, controllers and controls: legato, humanize, strum, chord, round-robin and articulation logic. They run sandboxed, deterministically, and never block the audio thread.
- **Skins.** An instrument's panel is drawn from a layout file with its own images (knobs, image strips, backgrounds, keyswitch colouring). DecentSampler `<ui>` panels, already kept by the M3 importer, appear as skins.
- **KSP compatibility.** A clean-room interpreter, written from NI's public KSP reference manual, runs a named subset of KSP. The script text comes in through the importer hook, so the Kontakt importer itself stays outside the repository.

**Hard boundary (DESIGN §8), unchanged:** no circumvention of encrypted or licence-locked libraries. A protected or encrypted script is reported plainly ("this script is protected; it does not run"). It is never unlocked.

## Contracts that shape every track (T0)

1. **Determinism.** M3 criterion 5 requires live output bit-identical to the offline render, and DESIGN §8 puts scripts on a non-real-time thread. Both hold under these rules:
   - **One schedule.** A script sees events in one fixed order, with sample-accurate timestamps, and emits events stamped in sample time. Live and offline use the same code and the same order.
   - **Lookahead for sequenced material.** For notes from the song, the script thread runs ahead of the audio thread by a fixed window in frames (T0: 4096), never in blocks, so the result does not depend on the block size. The audio thread consumes already-scripted events, so there is no added latency and the result equals offline.
   - **The budget is counted in interrupt points, not wall time.** Luau's interrupt fires on calls, returns and loop back-edges (T1a), so the count is deterministic with the compiler's optimisation level pinned. The memory cap is the other half of the guard, because a single built-in call can do a lot of work at one interrupt point. A callback that exceeds its budget is stopped at the same point live and offline, logged, and its partial output is dropped, the same way in both.
   - **Randomness is seeded per render,** like round robins in M3.
   - **Timers** (`wait`, KSP `wait()`) are in sample time, not wall-clock time.
   - **Starvation.** If the OS starves the script thread and the lookahead runs out live, the audio thread never waits. It plays the events unscripted for that block and counts a "script underrun", the way an audio underrun is counted. Oracle tests assert zero script underruns. The UI and `get_state` show the count.
2. **Instrument controls model.** A control is an id, a kind, a range and default, a display (unit, steps, labels), and a list of bindings: parameter targets, script variables, or both. It lives in `ph-core`, is saved in the native format, and is an automation and controller-lane target. Command family `sampler.control_*`; a `get_state` view, `controls`.
3. **Script host API.** One host runs both Luau and compiled KSP. The API covers:
   - callbacks: init, note, release, controller, control changed, timer;
   - actions: play a note, ignore an event, change tune, volume or pan of an event or voice, set a group or zone parameter, set a control, and log.
   - The sandbox has no file, OS, network or `require` access, and a memory cap per instrument.
4. **Native format.** `ui/` and `scripts/` change from reserved to used. The format version goes up by one, with a migration (older files simply have none) and an update to `docs/formats/haus-instrument.md`. Consequence (T0): an M3 build refuses instruments saved by M3b builds.
5. **Where KSP text comes from.** Importers already keep script text in `HausInstrument::extra` (key `ksp.script`, `ImportNoteKind::Kept`). M3b reads it from there.
   - An importer outside the repository (through the hook) supplies KSP text the same way and gets the KSP layer for free.
   - The public repository has generated KSP fixtures only.

## Sections (phases)

- **A:**
  - T0 contracts.
  - **T1 spikes and clean-room spec** (two parts):
    - (a) An `mlua` + Luau spike: licences against `deny.toml` (Luau and mlua are MIT); a build on all three CI OSes (Linux and macOS cannot be built locally, so CI proves it); the effect on the Miri job, since the C++ Luau VM is outside Miri and the job excludes it; and interrupt-hook instruction counting.
    - (b) A KSP spec written from the public reference manual into `docs/formats/ksp.md` by a clean-room spec role, like the FLP spec in M2.
- **B:**
  - **T2 Instrument controls:**
    - the model, commands and `get_state` view;
    - controls in the generic panel;
    - automation and lane targets;
    - DecentSampler `<ui>` bindings mapped to controls, which closes parity row F-DS-11;
    - `amplitude_onccN` and the volume route that controls need (decision 2).
  - **T3 Luau script host:**
    - the Luau engine inside `ph-script` (T0 created the crate);
    - the script thread, lookahead and instruction budget;
    - `sampler.script_set` and `sampler.script_log`;
    - the script panel (errors and log), and the live-latency readout (decision 5);
    - CC-triggered regions and the `first`/`legato` triggers (decision 2).
- **C:**
  - **T4 Skins:**
    - the layout format and its doc;
    - the renderer in `ph-ui`;
    - image strips;
    - keyswitch colouring;
    - DecentSampler `<ui>` drawn from its own images;
    - offscreen render tests.
  - **T5 KSP interpreter:**
    - KSP compiled to the host's instruction set;
    - the named subset;
    - unsupported built-ins logged with their line, never silently ignored;
    - a fuzzer in CI.
- **D:**
  - **T6 Wiring, the script editor and agent features:**
    - the script editor in the UI (decision 4): highlighting, errors on their line, live apply, undo;
    - KSP `ui_*` controls mapped onto controls and skins;
    - agent features: write a script, read its log, drive controls.
  - **T7 Integration, QA and tag.**

## KSP: the named subset that defines "done"

The full list goes in `docs/parity/ksp.md`, one row per callback and built-in, marked supported, approximated or unsupported. T1b checked every name against the public reference manual (Kontakt 8.0 edition) and corrected the list; `docs/parity/ksp.md` has 390 rows. The owner accepted (2026-12-15) the 67 proposed rows T5 implemented (real arrays `?`, `polyphonic` variables, `inc`/`dec`, `message` and others; 61 supported, 6 approximated): they are marked "accepted" there and are part of M3b. The rows still marked "proposed" (5 that T5 logs, and 26 with no spec yet) are outside M3b unless the owner adds them.

**Supported in M3b:**
- **Callbacks:** `on init`, `on note`, `on release`, `on controller`, `on ui_control`, `on persistence_changed`.
- **Language:**
  - variables `$`, `%`, `~`, `@`, `!` and `const`;
  - `if` and `select`;
  - `while`;
  - functions and `call`;
  - integer and real maths;
  - `wait`.
- **Events:**
  - `play_note`, `ignore_event`, `note_off`;
  - `change_tune`, `change_vol`, `change_pan`, `change_velo`, `change_note`;
  - `set_event_par`, `get_event_par`, `by_marks`.
- **Groups:** `allow_group`, `disallow_group`, `get_group_idx` (with `find_group` as a deprecated alias; T1b).
- **Companions the subset needs (T1b):** `set_event_mark`, `delete_event_mark`, `add_menu_item`, `get_ui_id`, `get_mod_idx`.
- **Controls:**
  - `ui_knob`, `ui_slider`, `ui_menu`, `ui_button`, `ui_switch`, `ui_label`;
  - `make_persistent`, `set_control_par` for the parameters the controls model has.
- **Engine parameters:** `set_engine_par` for volume, pan, tune, the filter cutoff and resonance, and the envelope attack and release. The rest are logged.

**Unsupported in M3b, always logged:**
- multi scripts;
- `on pgs_changed` and the `ui_table`/`ui_xy`/`ui_waveform` family;
- file functions (`load_array` from disk, `save_array`);
- engine parameters with no Beast Sampler equivalent.

## Acceptance criteria

M3b is done when all of these hold on `main`, with CI green on Windows, Linux and macOS:

1. **Agent acceptance test (MCP only).** A scripted agent:
   - **Controls:** loads a generated DecentSampler instrument whose `<ui>` has knobs bound to parameters; reads them with `get_state { view: controls }`; sets one and automates another over 8 bars.
   - **Luau:** loads a generated native instrument with a Luau script (a legato and humanize script that also plays a generated harmony note). The agent changes one line through `sampler.script_set`, reads `sampler.script_log`, and writes a 16-bar part.
   - **Check:** it renders both. The export matches the offline oracle, and `analyze` finds the harmony the script adds.
2. **Determinism and real-time safety.**
   - A scripted instrument's live output is bit-identical to the offline render, including script-generated notes, seeded randomness, `wait` timers and a budget overrun.
   - The audio thread never waits on a script and doesn't allocate under `assert_no_alloc` with scripts running.
   - A runaway script (an endless loop, or allocation over the cap) is stopped and reported without stopping playback.
   - Oracle tests assert zero script underruns.
3. **Sandbox.** Scripts cannot reach files, the OS, the network or other instruments. Tests try each and expect a plain error.
4. **KSP subset.**
   - Every supported row in `docs/parity/ksp.md` has a generated fixture that renders to a reference.
   - Every unsupported built-in, when used, is logged with its line.
   - The interpreter is fuzzed in CI.
   - A KSP script supplied through the importer hook by the test importer runs end to end.
5. **Skins.**
   - The layout format is documented.
   - A generated skin and a generated DecentSampler `<ui>` render offscreen to reference images.
   - Every skin control is readable and drivable by agents.
   - An instrument without a skin keeps the generic panel.
   - **Script editor:** an offscreen UI test edits a script in the editor, applies it during playback, sees an error on its line, and undoes the edit.
6. **Native format.** Instruments with scripts, controls and a skin save and reopen identically. Version-1 instruments migrate and still render identically.
7. **Performance.** The M3 reference project plus a scripted 64-voice instrument stays within the M3 30% DSP budget on the reference machine. The script thread's own load is reported separately.
8. **Coverage and parity.**
   - Every new command has schema and behaviour tests.
   - `docs/parity/ksp.md` and the M3b rows of `docs/parity/haus-sampler.md` are filled.
9. **By hand (owner).**
   - Load one of your own Pianobook DecentSampler libraries and use its panel.
   - Optionally, a Kontakt library through your private importer, outside the repository: its script runs, or each unsupported line is reported.

## Acceptance evidence (M3b/T7)

Status per criterion: **met** (by the named tests, which run in CI on Windows, Linux and macOS, and were run on the development machine, Windows 11, Ryzen 7 7800X3D, on branch `m3b/t7-qa`, which holds T2-T6), or **needs the owner** (with what to do). "On `main`, with CI green" still waits for PRs #13 (T5) and #14 (T6) and this branch to merge.

| # | Criterion | Status |
|---|---|---|
| 1 | Agent acceptance test (MCP only) | **met** by `controls_agent_tests` and `script_agent_tests` |
| 2 | Determinism and real-time safety | **met** by the `m3b_*` engine oracles and the no-allocation runs |
| 3 | Sandbox | **met** by the Luau and KSP sandbox tests |
| 4 | KSP subset | **met** by the fixtures, the fuzzer and the importer-hook test |
| 5 | Skins and the script editor | **met** by the offscreen `ph-ui` tests and `skin_agent_tests` |
| 6 | Native format | **met** by `native_format_tests` |
| 7 | Performance, 30% with a scripted 64-voice instrument | **met** on this machine; the owner re-runs it on the reference machine |
| 8 | Coverage and parity | **met** by the coverage guard and the two parity tables |
| 9 | By hand (owner) | **needs the owner** |

1. **Agent acceptance test.** **Evidence (met):** CI step "M3b acceptance (criterion 1, MCP only) and the script oracles (criterion 2)". Both tests drive a `Studio` only through the agent's MCP tool layer (`Agent`, the same tools `beast-studio-cli mcp --headless` serves, called in process).
   - **Controls:** `ph-control` `controls_agent_tests::an_agent_reads_sets_and_automates_imported_controls`. It imports a generated DecentSampler preset whose `<ui>` has a volume knob and a tone knob bound to a group effect's cutoff, reads both with `get_state { view: controls }` (value, bindings, not automated), sets the volume to 0.5, and automates the tone over 8 bars with a two-point clip, which the view then reports. It exports, and the export equals the offline oracle sample for sample, with sound in it.
   - **Luau:** `script_agent_tests::an_agent_scripts_legato_humanize_and_harmony_and_the_export_matches_the_oracle`. It loads the native `LegatoHarmony` example (legato, humanize and a harmony note), reads `sampler.script_log` (running, no errors), applies a script with a syntax error through `sampler.script_set` and reads the error on its line (the instance is not running), then applies the script with one line changed (the glide, 80 to 40 ms) and reads the log (running, no errors, the new glide logged), and writes a 16-bar part. The export is 16 bars and equals the offline oracle; the live run is bit-identical with zero script underruns; and `analyze` reads the chord the script adds, bar by bar, where the unscripted render reads only the played notes.
2. **Determinism and real-time safety.** **Evidence (met):** `ph-engine` `tests::m3b_scripts`, `m3b_luau`, `m3b_ksp` and `m3b_controls`, all with the simulated device at several buffer sizes against the offline render.
   - **Live equals offline:** `a_scripted_instrument_renders_live_exactly_as_offline`, `a_luau_script_renders_live_exactly_as_offline`, `a_luau_script_loops_and_wraps_identically`, `controller_lanes_reach_the_script_identically_live_and_offline`, `scripted_loops_mutes_and_loop_moves_match_live_and_offline` and `ksp_waits_random_and_overruns_render_live_exactly_as_offline`. These cover script notes, seeded randomness, `wait` timers and loops.
   - **Overruns and runaways:** `an_overrun_is_dropped_identically_live_and_offline` and `a_luau_budget_overrun_is_dropped_identically_live_and_offline` (dropped the same way live and offline); `a_runaway_allocation_stops_the_script_not_the_playback`.
   - **The audio thread never waits:** `a_starved_script_never_makes_the_audio_thread_wait`, `a_starved_luau_script_never_makes_the_audio_thread_wait` and `a_starved_link_counts_underruns`.
   - **No allocation:** every engine pull in these tests runs under `assert_no_alloc`. M3b/T7 added two named runs, `luau_scripts_running_never_allocate_on_the_audio_thread` and `ksp_scripts_running_never_allocate_on_the_audio_thread`. Each has a script with controls, live notes, a control move, a script edit and a stop/play, at buffers 256 on one thread and 64 on four; each asserts zero script underruns.
   - **Zero underruns:** the oracle tests and the criterion-1 Luau test assert `script_underruns == 0`.
3. **Sandbox.** **Evidence (met):**
   - **Luau:** `ph-script` `files_the_os_the_network_and_modules_are_not_there` and `instruments_cannot_reach_each_other`. Each access is a plain error, and the script keeps running.
   - **KSP:** `ph-script` `tests/ksp_sandbox.rs` (M3b/T7).
     - `ksp_file_functions_are_logged_with_their_line_and_touch_nothing`: `load_array`, `save_array`, `save_array_str`, `load_midi_file`, `save_midi_file` and `get_folder` are each logged with their line, the script goes on, and a file of the same name is untouched.
     - `ksp_has_no_way_to_the_os_or_the_network`: an unknown command is a compile error on its line.
     - `ksp_instruments_cannot_reach_each_other`.
4. **KSP subset.** **Evidence (met):**
   - **Fixtures:** `ph-script` `tests/ksp_fixtures.rs` has 31 generated fixtures, each with its expected events, and `parity_rows_match_the_engine`. Through the engine: `ph-engine` `every_ksp_fixture_plays_through_the_engine` and `ksp_fixtures_match_their_model_oracles`.
   - **Unsupported built-ins are logged:** an unsupported built-in compiles as unsupported and is logged as "unsupported: name (line n)" when used. `parity_rows_match_the_engine` checks every row of the table against the engine: each "logged" row is a known name that compiles as unsupported, and each supported or approximated row is built in. The fixtures check the logged line for the rows they use, and `ksp_sandbox.rs` checks the file functions.
   - **Fuzzing:** `ksp_fuzz` runs 400 cases in the normal test run. The CI job `ksp-fuzz` runs 200 000 generated and mutated scripts.
   - **Through the importer hook:** `ph-cli` `importer_hook::a_kspbox_script_plays_and_matches_its_oracle` (the test importer supplies KSP text, which runs end to end and matches its oracle) and `ksp_text_is_kept_as_a_script_and_protected_scripts_are_a_note`.
5. **Skins and the script editor.** **Evidence (met):**
   - **Format:** documented in [`docs/formats/haus-skin.md`](../formats/haus-skin.md).
   - **Offscreen renders:** `ph-ui` `tests/skins.rs`. `skins_render_to_their_reference_images_in_both_themes` renders a generated skin and a generated DecentSampler `<ui>` on the CPU, offscreen, against reference images in both themes. `an_instrument_without_a_skin_shows_the_generic_panel_and_the_toggle_reaches_it` and `a_missing_image_falls_back_to_the_apps_own_widget` cover the generic panel and the fallback.
   - **Agents:** `ph-control` `skin_agent_tests::an_agent_reads_sees_and_drives_an_imported_skin` reads every skin control, snapshots the panel and drives the controls.
   - **Script editor:** `ph-ui` `tests/sampler_script.rs` `the_editor_applies_during_playback_shows_errors_on_their_line_and_undoes`.
6. **Native format.** **Evidence (met):** `ph-control` `native_format_tests::scripted_controlled_skinned_instruments_reopen_identically_and_version_1_migrates` (M3b/T7).
   - **Version 2:** an instrument with controls, the `LegatoHarmony` Luau script and a skin, with a knob moved, is saved, reopened and saved again. The model, `instrument.toml`, `ui/skin.toml` and the script file are identical, and the render is bit-identical (and differs from the unscripted render).
   - **Version 1:** the M3 fixture `ph-formats/tests/fixtures/m3-instrument` opens and renders identically after a version-2 resave.
   - **Also covered:** `ph-formats` `instrument::tests` (`version_two_round_trips_controls_scripts_and_skins`, `a_skin_saves_to_ui_skin_toml_and_reopens_identically`, `version_one_files_load_unchanged`, `bad_version_two_parts_are_refused`) and `tests/migration.rs`.
7. **Performance.** **Evidence:** `cargo xtask perf --report`, 48 kHz / 256 frames, median of 5 runs of 2000 blocks per report, measured 2026-12-15 on this development machine with nothing else running or building. Base (`origin/main` 3871b71, which already has the T3 scripted-piano bench) and head (this branch, T2-T7) were run alternately, three times each, 14:40 to 15:05. Every run is listed. All loads are the mean DSP load in percent of the buffer, adjusted for the simulated device's prefetch and script waits unless marked (see M3 criterion 6 for why); the script thread's own load is its busy time divided by the audio time, reported separately.

   | load | base-1 | head-1 | base-2 | head-2 | base-3 | head-3 |
   |---|---|---|---|---|---|---|
   | reference, all cores | 8.79 | 8.79 | 8.75 | 8.67 | 8.78 | 8.78 |
   | + stretched + automation, all cores | 9.29 | 9.29 | 9.24 | 9.25 | 9.28 | 9.29 |
   | + 64-voice piano, all cores | 12.31 | 12.22 | 12.33 | 12.22 | 12.31 | 12.25 |
   | + piano with lanes, all cores | 12.56 | 12.50 | 12.54 | 12.47 | 12.53 | 12.48 |
   | + piano with lanes and Luau, all cores (adj) | 12.72 | 12.64 | 12.71 | 12.67 | 12.76 | 12.67 |
   |   same, as measured | 19.97 | 20.01 | 20.35 | 20.19 | 20.37 | 20.35 |
   |   same, worst block (adj) | 25.11 | 27.29 | 24.42 | 26.03 | 26.96 | 23.96 |
   |   script thread, all cores | 0.22 | 0.22 | 0.21 | 0.22 | 0.22 | 0.22 |
   | + piano with lanes, one thread | 54.41 | 54.38 | 54.48 | 54.24 | 54.31 | 54.46 |
   | + piano with lanes and Luau, one thread | 54.56 | 54.78 | 54.53 | 54.30 | 54.34 | 54.49 |
   |   script thread, one thread | 0.26 | 0.28 | 0.26 | 0.26 | 0.26 | 0.27 |

   **Criterion 7: 12.67% (head, median; 12.64-12.67) against the 30% target**, 20.0-20.4% as measured. The Luau script adds about 0.2 points over the same piano with lanes unscripted (12.48%), and the script thread's own load is **0.22%** of real time on all cores (0.26-0.28% on one thread). Head is within run-to-run noise of base on every load (all differences under 0.1 points, mostly in head's favour), so T5-T7 cost nothing measurable. Worst blocks (24-27%) sit at each bar's 64-note burst, as in M3. `perf/baseline-7800x3d.json` is **not** changed; the reference-machine run and `--update` are the owner's.
8. **Coverage and parity.** **Evidence (met):**
   - **Commands:** `ph-control` `coverage::every_m3b_command_is_called_by_a_behaviour_test_and_refuses_unknown_params` covers all eight M3b commands (`sampler.control_add`, `control_set`, `control_bind`, `control_remove`, `script_set`, `script_log`, `script_persist`, `skin_set`). Each is run by a behaviour test and refuses unknown parameters. `every_served_command_passes_the_schema_test` gives every command its schema test.
   - **[`docs/parity/ksp.md`](../parity/ksp.md):** 390 rows, every column filled. The scope column reads 90 planned, 67 accepted, 5 proposed, 199 unsupported, 3 deprecated alias and 26 no-spec. The results are 148 supported, 12 approximated and 230 logged.
   - **[`docs/parity/haus-sampler.md`](../parity/haus-sampler.md):** 144 rows, every one with a test. The M3b rows cover controls, CC-triggered regions, `first`/`legato` and `amplitude_onccN`, scripts and panels.
9. **By hand (owner).** Run [`M3b-owner.md`](../manual-tests/M3b-owner.md):
   - a Pianobook DecentSampler library: its panel, skinned and generic;
   - automating a control;
   - a scripted instrument played live, and its latency readout;
   - optionally, a Kontakt library through your private importer.

   The checklist says what to expect, for example that non-PNG skin images fall back to the app's own widgets.

### Also checked in M3b/T7

- **Race sweep.** Studio tests read two snapshots that trail a command. They now read them through one shared helper, `ph-control` `src/test_util.rs`:
  - `wait_for` polls with a single 20 s deadline;
  - `committed` reads the session's committed project, which is synchronous;
  - `settled` waits until the engine runs that project and every script instance is made.

  Eleven test modules changed, about 38 functions in all (tests and their helpers, counted by diff hunk): `catalogue_tests`, `cc_agent_tests`, `controls_agent_tests`, `ksp_ui_agent_tests`, `m2_agent_tests`, `plugin_tests`, `record_tests`, `sampler_agent_tests`, `script_agent_tests`, `skin_agent_tests` and `tests.rs`. `test_util.rs` is the new helper. Six local copies of a wait loop were removed, and four reads of the bridge's lagging snapshot became `committed` reads. The `plugin_tests` checks for "no instance yet" now wait for the engine to settle first, so they no longer pass before the engine has built anything. `ph-cli`'s async `wait_for` and `ph-ui`'s harness `settle` serve other kinds of test and stay where they are.
- **A control move straight after a script change (verdict: a bug, fixed).**
  - **The bug:** when a control move came in while the plan with the new script was still waiting for the audio thread, the engine compiled the move into a fresh plan and dropped the waiting one. The new instance then started with the moved value as its starting value, so KSP `on ui_control` (and Luau `on_control`) never heard the move. Whether the script heard it depended on thread timing.
  - **The fix:** the engine now carries the values the script was told (`Carried`, from the dropped plan's shadow) into the plan that replaces it, so the move reaches the script as a move (`ph-sampler` `set_script_baseline`).
  - **The test** has no timing wait: `ph-engine` `a_control_moved_before_the_new_script_runs_still_reaches_on_ui_control` asserts that an edit and a move in the same block give the same messages as an edit and a move 256 frames apart. It fails without the fix. The `ksp_ui_agent_tests` move tests now move at once, with no wait for the plan.
  - **The contract:** [`script-host.md`](../formats/script-host.md) §2, and a contract-log row in `AGENTS.md`.
- **Full checks** (clean, own target dir): `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --no-fail-fast -- --test-threads 2` (1338 passed, 0 failed, 2 ignored), `cargo xtask check`, `cargo xtask notices --check`, `cargo xtask golden` (no reference changed), `cargo deny check`, the new CI step's two commands (`ph-control` 3 passed; `ph-engine --features luau` `m3b_` 32 passed, the Luau oracles included: without the feature the step ran only 20 and skipped `m3b_luau`, so the step now passes `--features luau`), and the KSP fuzzer's CI run (`PH_KSP_FUZZ_CASES=200000 PH_KSP_FUZZ_SEED=20261215 cargo test -p ph-script --release --test ksp_fuzz`, passed in 364 s) all pass on Windows, run 2026-12-15 with at most 4 compile jobs. Miri and loom were not run locally (they run in CI). Linux and macOS cannot be built here (the plugin host builds a C shim): CI covers them, including the Luau build.

### Owner sign-off items

1. **Criterion 9:** the checklist [`M3b-owner.md`](../manual-tests/M3b-owner.md), with your own Pianobook library, MIDI keyboard and audio device; optionally, a Kontakt library through your private importer.
2. **Criterion 7:** on the reference machine, quiet, run `cargo xtask perf --report`. If the figures hold, `cargo xtask perf --update` records the M3b loads (`piano_luau_*`) in the baseline. That was not run here: `perf/baseline-7800x3d.json` is unchanged.
3. **Merging:** PRs #13 (T5) and #14 (T6), then this branch, with CI green on all three platforms.
4. **The tag `v0.4.0-m3b`** needs your OK. The notes are ready in [`docs/releases/v0.4.0-m3b.md`](../releases/v0.4.0-m3b.md), and `CHANGELOG.md` has its `[v0.4.0-m3b]` section. The workspace version is now 0.4.0.

## Risks

- **Luau's C++ build on CI**, on the macOS and Linux runners. Spike T1a settles this first, before anything depends on it.
- **KSP breadth.** Real Kontakt scripts lean on engine parameters that the Beast Sampler does not have. The named subset and the logging keep this honest. Real coverage is only measured on the owner's machine, through the private importer.
- **Lookahead and live input.** Live notes take the one-block path (decision 5). Recording a live performance stores the input, so a re-render is deterministic.
- **Skins vs. themes.** A skin draws its own images, while the rest of the app follows Neon Slate or Red Line. Skins sit inside the instrument window only.
