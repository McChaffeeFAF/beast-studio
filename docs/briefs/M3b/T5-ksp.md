# Brief M3b/T5: KSP interpreter

**Repo:** `E:\patternhaus`. Work in the worktree `local/wt/m3b-t5` on branch `m3b/t5-ksp`, with `CARGO_TARGET_DIR=E:\patternhaus\target\wt\m3b-t5`. See AGENTS.md "Local layout".

## Clean room (read this first)

You are the **implementation side** of a clean-room pair. T1b wrote the spec from NI's public KSP reference manual; you implement from that spec only.

- **Read:** `docs/formats/ksp.md`, `docs/parity/ksp.md`, and `docs/formats/ksp-fixtures/` (23 generated scripts and their README).
- **Do not read:** NI's KSP reference manual or any other Kontakt documentation, and any third-party KSP compiler, interpreter or editor source (SublimeKSP, Nils Liberg's KScript Editor and others). Don't search the web for KSP.
- **When the spec is silent or ambiguous,** don't guess from memory of Kontakt. Pick the simplest reading, mark it in `ksp.md` Part 7 ("Deliberate deviations") or as an open question, and list it in your report.

**Hard boundary:** no Kontakt files are touched, decrypted or parsed. Protected scripts stay "this script is protected; it does not run" (script-host.md §9). The public repository has generated fixtures only.

**Read also:**
- `docs/milestones/M3b.md`: contracts 1, 3 and 5, the KSP named subset, and acceptance criterion 4.
- `AGENTS.md`: the contract log, including the M3b T0–T3 rows.
- `docs/formats/script-host.md`: all of it. You implement this host contract for KSP, just as the Luau engine does.
- **The engine you plug into:**
  - `crates/ph-script/src/engine.rs` (`ScriptEngine`, `Ctx`, `charge`, the actions), `lib.rs` (`create_engine`, `runs`), `types.rs`;
  - the Luau engine in `luau.rs`, as the worked example of an engine: reset, budget, log lines and errors.
- **`ph_core::ksp_script_from_extra`** and the importer-hook test importer (search `ph-sampler-formats` for the hook and its tests).

**Another agent (T4) is building skins at the same time.** It owns `ph-ui` skin code, the layout format, and DecentSampler `<ui>` as a skin. Stay out of those. Turning KSP `ui_*` declarations into instrument controls and skins is **T6**, not yours (see deliverable 3).

## Deliverables

### 1. The KSP engine
- **What it is:** a `ScriptEngine` for language `ksp` in `ph-script` (a `ksp` module, with a feature only if it needs one). It is pure Rust, with no new C dependency.
- **The pipeline:**
  - lexer, parser and checker;
  - compile to a small instruction form (a tree-walker over a checked tree is fine if it meets the budget rule);
  - the interpreter.
- **Errors:** a parse or check error is a script error with its line, and the instrument plays unscripted (as for Luau).
- **Budget:** one interrupt point per statement or loop iteration, charged through `Ctx::charge` (script-host.md §4). An overrun drops everything the callback did, the same way live and offline.
- **`wait()`:** suspends a callback in sample time, and each part after a `wait` gets a fresh budget. KSP callbacks can run concurrently (ksp.md §2.2); implement that model exactly as the spec states it.
- **Randomness:** `random()` uses `Ctx::random_range`, so it is seeded per render.
- **Reset:** a fresh instance at every reset (`fresh_on_reset` true), like Luau. Persistent variables survive it (deliverable 3).

### 2. The named subset
Implement every row marked **supported** in `docs/parity/ksp.md`. That is the M3b.md subset with T1b's corrections:
- **Callbacks:** `on init`, `on note`, `on release`, `on controller`, `on ui_control`, `on persistence_changed`.
- **Language:** variables `$ % ~ @ !` and `const`, `if`/`select`/`while`, functions and `call`, integer and real maths, and `wait`.
- **Events:** `play_note`, `ignore_event`, `note_off`, `change_tune`/`vol`/`pan`/`velo`/`note`, `set_event_par`/`get_event_par`, marks and `by_marks`.
- **Groups:** `allow_group`, `disallow_group`, `get_group_idx` (`find_group` as a deprecated alias that logs once).
- **The companions:** `set_event_mark`, `delete_event_mark`, `add_menu_item`, `get_ui_id`, `get_mod_idx`.
- **Engine parameters:** `set_engine_par` for volume, pan, tune, cutoff, resonance, attack and release. Each maps onto the host's `EngineParam`s, which T2 and T3 made audible.

**Unsupported, but always logged:** every unsupported built-in, callback or engine parameter that a script uses is logged **by name with its line**. The script then carries on where ksp.md says it does. Never ignore one silently.

### 3. Controls and persistence (the engine side only)
- **Widgets in the script:** `ui_knob`, `ui_slider`, `ui_menu`, `ui_button`, `ui_switch` and `ui_label` declare script variables. `on ui_control` fires on the host's control-changed callback for the control whose `name` matches the variable (script-host.md §8).
- **`set_control_par`:** moves the parameters the controls model has.
- **`make_persistent`:** values write back through the path script-host.md §7 describes (`InstrumentScript.persistent`, never from the audio thread). This is the write-back T3 left to you. `on persistence_changed` then fires as ksp.md says.
- **Not yours:** creating `[[control]]` entries from a script's declarations on import, and drawing them, are **T6**. Leave a clear seam (for example, a function that returns the declared widgets) and say where it is.

### 4. Fixtures and references
- **Every fixture plays:** each of the 23 fixtures in `docs/formats/ksp-fixtures/` runs against a generated native instrument (code-generated, like T3's examples; nothing under `assets/`). Each renders to a reference through `xtask golden`, or with an oracle assertion where a sound reference isn't the right check.
- **Live equals offline:** for the fixtures with `wait`, randomness and an overrun.
- **Every supported row has a fixture:** if a supported row in `docs/parity/ksp.md` has none, add a generated one. Fill in the parity table's status column from what actually passes.
- **Fixtures 22 and 23:** assert the exact log lines.

### 5. The importer hook, end to end
A KSP script supplied through the importer hook by the test importer runs end to end:
- it imports and becomes `scripts/main.ksp`;
- it plays;
- the render matches the oracle;
- its unsupported lines appear in `sampler.script_log`.

This is the last part of criterion 4. `sampler.script_set` with language `ksp` also works, so an agent can write KSP.

### 6. A fuzzer in CI
- **What it fuzzes:** the lexer, parser and checker, plus a bounded run of the interpreter, on stable Rust. Use `proptest` or a seeded generator over the grammar and over mutated fixtures, not `cargo-fuzz`, which needs nightly.
- **What it must hold:** no panics, no hangs (the budget bounds every run), and memory stays bounded.
- **In CI:** a short run in the normal test job, plus a longer one as its own CI job (non-blocking is fine) in `.github/workflows`. Check the job with `cargo xtask check`'s workflow lint.
- **New dependencies:** they need `deny.toml` and the notices regenerated (`cargo xtask notices`).

## Rules
- **Additive, migration-safe and documented.** Contract changes get a row in the AGENTS.md contract log. The M1–M3 and M3b T2/T3 golden renders must not change. If one has to, stop and say why in your report.
- **Clean room,** as above.
- **No visible windows,** and never open the real audio or MIDI device.
- **Build load:**
  - at most 4 compile jobs (`-j 4`), one build at a time;
  - tests with `--test-threads 2`.
- **Checks:**
  - `cargo fmt`;
  - `clippy --workspace --all-targets -D warnings`;
  - `test --workspace --no-fail-fast`;
  - `cargo xtask check`;
  - `cargo xtask notices --check`;
  - `cargo deny check`;
  - `cargo xtask golden`.
- **Edits:** never pipe a test's exit status through `grep`. Write multi-line Python edits as script files, not heredocs (heredoc edits have inserted NUL bytes in this repo).
- **Commits:** commit increments with `git commit -s` and a `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` line. Don't merge or push.

## Report back
- each deliverable, with file paths;
- the instruction form and how the budget is charged;
- every spec ambiguity you resolved, and how (also recorded in `ksp.md`);
- the parity rows changed (counts by status);
- test counts (total and new), and what the fuzzer found, if anything;
- shared files touched;
- anything in M3b.md or the spec that is wrong or underspecified;
- the commit list.
