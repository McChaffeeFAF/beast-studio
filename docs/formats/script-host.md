# The script host (M3b)

How a Beast Sampler instrument's script runs: what it is called with, what it can do, in
which units, how much it may spend, where its randomness comes from and what it cannot
touch. This is the contract the Luau host (M3b/T3) and the KSP layer (M3b/T5) implement;
M3b/T0 defines it and proves it with a Rust test engine. Code: `crates/ph-script`
(re-exported as `ph_sampler::script`), the engine side in `crates/ph-engine/src/script.rs`.

**Luau scripts run since M3b/T3** (the API for authors: [`luau-api.md`](luau-api.md)); **KSP
scripts since M3b/T5** (the subset and every Beast decision: [`ksp.md`](ksp.md), what runs:
[`../parity/ksp.md`](../parity/ksp.md)). A KSP name outside the subset is logged with its line
and skipped; a script that does not compile is a script error with its line, and the
instrument plays unscripted. `sampler.script_log` says when each language runs.

## 1. Time

All script time is **sample time**: frames since the script instance's last **reset**
(`SampleTime = u64`, the sampler's clock). A reset happens on transport stop, seek, play
mode change, count-in, and play start, and when the instrument's node is rebuilt (any edit
to the instrument or its script makes a new instance at time 0). Wall time never enters.

### Determinism and the lookahead

A scripted channel's **sequenced** notes (pattern and song notes) reach the script
`LOOKAHEAD_FRAMES = 4096` frames ahead of the audio (85 ms at 48 kHz). The engine's lead
walks the note stream to 4096 frames past each chunk's end, sends every note-on and
note-off it passes, then a **horizon** ("every sequenced event before time *h* has been
sent"). The script thread runs callbacks in a fixed order and the sampler takes the
actions due in each block. Because the lead depends only on the timeline and chunk ends
plus a fixed number of frames, and the host's order does not depend on where horizons fall,
**live and offline renders run every callback with identical input and produce identical
actions**, whatever the block or buffer size (tested: `ph-script`
`how_horizons_cut_the_input_never_changes_the_actions`, `ph-engine`
`a_scripted_instrument_renders_live_exactly_as_offline`).

**Live input** (a keyboard, preview notes) takes the one-block path: it is stamped one
block (`max_frames`) after it arrives and runs at once, so it is heard one block late on a
scripted instrument and on time on an unscripted one (`live_latency_frames`; reported as
`latency_frames` by `sampler.script_log` and `get_state { view: controls }`; tested:
`preview_notes_on_a_scripted_channel_are_one_block_late`). Because the delay is one block,
**live input to a scripted instrument is not bit-identical across block sizes**; sequenced
notes are.

**Order of callbacks at the same sample time** (settles the tie T1 left open):

1. timers due at that time, in the order they were set;
2. then incoming events, in the order the engine sent them. The engine sends a segment's
   events sorted by (time, note-offs before note-ons, key, note id), the same order it
   gives an unscripted instrument's events.
3. A callback's own actions are stamped at the callback's time unless it says otherwise.

**Discontinuities.** Loop wrap: the lead wraps where the transport will and releases its
notes at the loop end. Song end (offline): notes are released once at the end, nothing is
sent after. Plan swap keeping the node: the lead re-finds its place in the new note stream;
notes in the window it already passed are not re-sent, so **an edit to a scripted channel's
notes is heard up to 4096 frames later** (deterministic: plan swaps install on chunk
boundaries in both renders). **Transport jumps:** in steady play the lead's position at each
chunk start equals the transport's. When they differ (the loop region set, moved or cleared
while playing, a tempo edit moving the loop points), the notes already sent cannot be taken
back, so the channel is cut and restarted like a seek: an all-notes-off and a script reset
(tested: `a_scripted_channel_is_cut_only_when_the_transport_jumps`; regular wraps, pattern
loops and the song end never cut). Choke groups do not cut a scripted channel's sequenced notes
in T0.

### Underruns

On a real device the audio thread **never waits** for the script thread. A block whose
actions are not ready is a **script underrun**: the block's incoming notes play unscripted,
actions that arrive later for that block are dropped, and `EngineStats.script_underruns`
(beside `underruns`, engine-wide, shown by `get_state { view: controls }`) goes up. The simulated device waits up to 5 s per block (as streaming does) and offline renders up to
60 s, so oracle tests compare equal data and assert zero underruns. Past those limits the
block counts as an underrun live; **offline, a script that did not answer in time is a
render error** (`EngineError::Script`, "script error: …"), never a silent unscripted block
(M3b/T3; tested: `an_offline_script_timeout_is_a_render_error`).

## 2. Callbacks (events)

| Callback | Event | Fields |
|---|---|---|
| `init` | once, before any event | – |
| `note` | `NoteOn` | `id` (u32), `key` 0..=127, `velocity` 0..=1, `pan` −1..=1, `tune` semitones |
| `release` | `NoteOff` | `id`, `key`, `velocity` 0..=1 |
| `controller` | `Controller` | `controller` 0..=127 MIDI CC, 128 = pitch bend, 129 = channel pressure; `value` 0..=1 (bend −1..=1) |
| `control` | `Control` | `control` (control id), `value` in the control's range |
| `timer` | `Timer` | `token` (u64, from `set_timer`) |

Since T3 the engine also sends `controller` and `control`:

- **Controller lanes** (a pattern's CC and pitch-bend lanes on a scripted channel) go
  through the lead like notes: walked ahead, chased (the value at the position is re-sent)
  at play start, after a resync and at every loop wrap, so `controller` callbacks from lanes
  are **identical live and offline at any block size** (tested:
  `controller_lanes_reach_the_script_identically_live_and_offline`). At one time, a
  segment's events go note-offs, then controllers, then note-ons.
- **Live controllers** (a hardware CC, the typing keyboard's mod wheel) take the one-block
  path, like live notes.
- **`control`**: a control moved by its parameter (a project edit, automation, a learned
  CC) reaches the script at the start of the next block, on the one-block path. These are
  deterministic for a given block size but **not across block sizes**. A control the script
  moves itself (`set control`) does not call it back. **A move never folds into a restart
  (M3b/T7):** when a control moves after an edit that remakes the script (`sampler.script_set`,
  an instrument edit) but before the audio thread started the plan with that new instance,
  the plan that carries the move makes the instance again, starting from the values the
  unrun plan had (its `init` sees them), and the move reaches it at its first block, after
  `init`. So the script hears the move whether or not the earlier plan ran (ph-engine
  `a_control_moved_before_the_new_script_runs_still_reaches_on_ui_control`). Before T7 the
  instance started at the new value and the callback did not run.
- The sampler still applies controllers itself (crossfades, conditions, CC triggers): the
  script hears them, it does not filter them.

Note ids: the engine's sequenced notes use `0x4000_0000 | n`, preview/live notes count from
0, and notes a script makes have `SCRIPT_NOTE_BIT = 0x8000_0000` set, so ids never collide.

## 3. Actions

| Action | Effect | Units |
|---|---|---|
| ignore event | the incoming note (or its release) does not play | – |
| play note | starts a note, optionally as the **child** of a sounding note, optionally with a duration | key 0..=127, velocity 0..=1, duration frames |
| release note | releases a note the script started (and its children) | – |
| change tune | of the incoming note or a sounding note; absolute or relative | semitones |
| change volume | as above | dB |
| change pan | as above | −1..=1 |
| set group / zone param | `gain` (linear), `volume` dB, `pan`, `tune` semitones, `cutoff` Hz, `resonance` dB, `attack`, `release` s | as listed |
| set control | moves an instrument control | the control's range |
| log | a line in the script log, with level and script line | – |
| set timer | a `timer` callback after *n* frames | frames |

A child note without a duration is released with its parent. A child of a note that is not
sounding does not start. Since T3 the sampler plays every action: per-note tune, volume and
pan (applied from the next 32-frame control period; the incoming note's own changes ride on
its note-on), group and zone `gain`, `volume`, `pan` and `tune` (offsets over the model's
values, kept until the instance resets), a group's `cutoff` and `resonance` (replacing the
filter's, following sounding notes) and `attack` and `release` (replacing the amplitude
envelope's, for later notes; since the T2 merge), and control moves. Those four do nothing
on a zone or, for the filter two, on a group without a filter. What `init` does (group parameters, controls) survives the play-start reset: it is
delivered with the first input after it (T0 dropped it).

## 4. Budget

Each callback has a budget of **interrupt points** (`Budget::interrupts`, default
1 000 000; settled in T3, see "The numbers" below). The engine counts them through
`Ctx::charge`: for Luau, the interrupt hook's firings (calls, returns, loop back-edges and
string pattern-matching steps, **not** single instructions); for the KSP layer, one per
instruction executed (each statement, and each pass of a loop: its test and its jump back),
plus one per 16 cells an array initializer fills (M3b/T5, [`ksp.md`](ksp.md) Part 8). The count is deterministic only with the **Luau compiler
optimisation level pinned** (T1 used level 1) and may change with a Luau upgrade (a golden
re-render then shows it).

A callback that exceeds its budget stops at the same point live and offline. **Everything
it did is dropped** (its actions, timers and notes); the triggering note plays (or
releases) as if unscripted; the overrun is logged ("the note callback ran past its budget
of N interrupt points and was stopped; what it did is dropped"). Running out of budget
**must not be catchable by the script** (`pcall` in Luau; T1 confirmed this can be
arranged).

The budget is not a complete guard on its own: one interrupt point can do a lot of work (a
64 MB `string.rep` is a single point). The **memory cap** is the other half: an instance
may hold `Budget::memory_bytes` (default 16 MiB). Going over stops the script
**for good**: the instrument plays unscripted from then on, and the log says so.

**The numbers (M3b/T3, Luau 0.748, level 1).** Measured by bisection over a 64-note chord with
controllers, releases and a legato run (`ph-script`
`real_scripts_use_a_sliver_of_the_budget_and_the_memory_cap`): the three shipped examples
and the perf bench's piano script need at most **6–9 interrupt points per callback** and run
under a memory cap of **0.55–0.58 MB** (almost all of it the bare sandboxed state). A runaway
callback stopped at 1 000 000 points takes about **13–17 ms** on the owner's machine, under
the 85 ms lookahead, so one runaway does not starve the audio even live. So the budget stays
**1 000 000** (five orders of magnitude over real scripts, one runaway well inside the
lookahead) and the cap **16 MiB** (about 28 times a script's need; at most 16 MiB per
scripted channel). Each part of a callback after a `wait` gets a fresh budget. C loops
(`table.concat`, `table.sort` without a comparator, `string.rep`) cost one or two points
whatever their size, so the cap, not the budget, bounds them (`c_loops_cost_one_point`).

**State across a reset (T3).** A Luau instance is made new at every reset (stop, seek, play
start): its variables go and `init` runs again, so a play after a stop renders exactly like a
fresh offline render (`a_play_after_a_stop_starts_the_script_afresh`). The sampler drops
what the script changed with it: group and zone offsets go, and controls the script moved
return to the values the engine set. The Rust test engine keeps its state
(`ScriptEngine::fresh_on_reset`, default false).

## 5. Randomness

Scripts get randomness only from the host (`Ctx::random`): a per-instance stream seeded
`script_seed(node_seed) = splitmix64(node_seed ^ 0x5C21_95ED_0B5E_7A11)`, where the node
seed is the engine's deterministic per-channel seed. The stream restarts at every reset,
like the sampler's round robins. Luau's `math.random` is replaced by this generator.

## 6. Sandbox

A script has no file, OS, network, process, clock or module access. For Luau (T3):

- remove mlua's default `require` **before** enabling sandbox mode;
- load scripts as **text only**, never bytecode;
- replace `math.random` (and `math.randomseed`) with the host-seeded generator;
- remove `gcinfo` and `print` (logging goes through the host's `log`);
- never let `tostring` of a table or function (it contains addresses) reach rendered or
  logged reference output;
- `pairs` order is stable for string and number keys only: scripts that need an order over
  other keys must sort.

Engines are **made on the script thread** and live there (a Luau state is not `Send`): the
engine is handed a factory and the script text, never an engine (`ScriptFactory`,
`ScriptPort::start`). The audio thread exchanges only plain `Copy` values with the script
thread through preallocated rings; it never allocates, locks or waits on a real device.

## 7. Where things live

| Thing | Where |
|---|---|
| script text and language | `instrument/<i>/script` (`InstrumentScript`): one patch, author-attributed, one undo step (`sampler.script_set`) |
| saved form | `instrument.toml` `[script] language, file`; the text in `scripts/<file>` |
| persistent values | `InstrumentScript.persistent` (by variable name; numbers, strings, booleans or lists of them), saved as `[script.persistent]`. The host is to write them back as an ordinary patch of `instrument/<i>/script`, never from the audio thread. Done in M3b/T5 for KSP: the engine reports an instance's values (`ScriptInstanceStatus.persistent`, from `ScriptHost::take_persistent`, after each callback that changed them and after each load), and the command `sampler.script_persist` writes them as one undoable patch, only when they differ. **Every save writes them too** (owner decision 2026-12-15, M3b/T6): `file.save` and `file.save_as` write the reported values into what they save (and `sampler.save_native` into the instrument it writes), not into the session, so a save adds no undo step and the history stays as the person made it; the output's `script_persistent` lists the instruments written. A persistent KSP widget bound to a control also gives the saved control its reported value (`ksp_ui::persistent_control_values`), since a bound widget starts from its control. `sampler.script_set` keeps the reported values, else the saved ones. `sampler.collect` writes no instrument file. An `on init` that fails reports nothing, so saved values are never overwritten with defaults. Luau has no persistence call. They are excluded from the node's identity, so writing them does not rebuild the node or restart the script. Trade-off: a write-back re-patches the whole script object (text included) into history; T3 may give them their own path if that proves heavy. |
| log | per instance, the latest 500 lines, read by `sampler.script_log` |
| underrun counter | `EngineStats.script_underruns` (engine-wide) |
| latency | `live_latency_frames`: one block when scripted, else 0 |

## 8. Controls and KSP widgets

KSP widget kinds map to control kinds (settles T1's open point):

| KSP | `ControlKind` |
|---|---|
| `ui_knob` | `knob` |
| `ui_slider` | `slider` |
| `ui_menu` | `menu` (items become `display.labels`) |
| `ui_button` | `button` |
| `ui_switch` | `switch` |
| `ui_label` | `label` |

Other widgets (`ui_value_edit`, `ui_table`, `ui_xy`, `ui_waveform`, `ui_level_meter`,
`ui_file_selector`, `ui_text_edit`) have no control kind in T0; the KSP layer (T5) logs them
as unsupported at load (with their line) and skips the declaration. A control's `name` is the
KSP variable name (identifier rules: letters, digits and `_`, not starting with a digit, at
most 64); bindings to script variables use the same rule.

**How T5 ties them (M3b/T5).** A widget is bound to the instrument control whose name is its
variable name without the prefix (exact, else ignoring case). Moving the control runs
`on ui_controls`, then that widget's `on ui_control`, with the widget's variable already set
(a menu's control value is the entry's index). The script moves the control with
`set_control` when it assigns the widget after `on init` or sets `$CONTROL_PAR_VALUE`; the
other control parameters it sets (label, unit, range, position, hiding, …) are kept in the
engine for the UI. **Seam for T6:** `ph_script::ksp::declared_widgets(source, info)` returns
every declared widget (`ksp::Widget`: kind, range, value, default, menu entries, label,
text, unit, help, automation, hiding, persistence, bound control and line) as `on init`
leaves them, without a running instance (and `position`, M3b/T6), with
`ksp::skipped_widgets(source)` for the widgets without a control kind. **M3b/T6** builds the
controls and a generated skin from it on import and on `sampler.script_set`
(`ph_sampler_formats::ksp_ui`), and settles the load rule: a bound widget always takes its
control's value, so the model's control and the script never disagree ([`ksp.md`](ksp.md)
Part 8).

## 9. Protected scripts

An importer that meets a protected or encrypted script never decrypts or unlocks it: it sets
`extra["ksp.protected"]` to a short reason, and the import turns that into a `skipped` note
"this script is protected; it does not run". Plain KSP text kept as `extra["ksp.script"]`
becomes the instrument's `ksp` script (`scripts/main.ksp`) on import, with a `kept` note
(`ph_core::ksp_script_from_extra`).
