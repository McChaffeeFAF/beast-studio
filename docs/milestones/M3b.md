# Milestone 3b: Scripts, controls and skins

Status: **approved 2026-12-14, not started.** Nothing below is built yet. The plan implements DESIGN.md as decided: §8 (scripting, the KSP compatibility layer, declarative skins), plus the parts of §4, §5 and §9 that they touch. These three items were moved out of M3 into M3b (M3.md, decision 1). The 96% weekly usage stop still applies.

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

## Risks

- **Luau's C++ build on CI**, on the macOS and Linux runners. Spike T1a settles this first, before anything depends on it.
- **KSP breadth.** Real Kontakt scripts lean on engine parameters that the Beast Sampler does not have. The named subset and the logging keep this honest. Real coverage is only measured on the owner's machine, through the private importer.
- **Lookahead and live input.** Live notes take the one-block path (decision 5). Recording a live performance stores the input, so a re-render is deterministic.
- **Skins vs. themes.** A skin draws its own images, while the rest of the app follows Neon Slate or Red Line. Skins sit inside the instrument window only.
