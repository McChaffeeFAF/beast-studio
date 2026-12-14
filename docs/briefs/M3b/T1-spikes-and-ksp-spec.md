# Brief M3b/T1: The Luau spike and the KSP specification (clean room)

Two independent parts, each in its own worktree. Do part (a) first, because its CI run takes a while, then part (b) while CI runs.

**Read first:** `docs/milestones/M3b.md` (all of it), `AGENTS.md` (the clean-room policy and "Local layout"), DESIGN §8, `deny.toml`, `.github/workflows/ci.yml`.

## Part (a): the `mlua` + Luau spike

**Worktree:** `local/wt/m3b-t1a`, branch `m3b/t1a-luau-spike`, `CARGO_TARGET_DIR=E:\patternhaus\target\wt\m3b-t1a`.

The question this answers: **can Beast Studio embed Luau through `mlua` (the `luau` feature) on all three CI operating systems, within our licence policy, with the controls M3b contract 1 needs?** This branch is throwaway. It is never merged. Only its findings are kept.

1. **Spike crate:** add a small workspace member, `tools/luau-spike`, that depends on `mlua` with the `luau` feature (vendored build). Do not touch `ph-script`; T0 is creating it right now.
2. **Prove each of these with a test in the spike crate:**
   - **Sandbox:**
     - Luau's sandbox mode is on;
     - `io`, `os`, `require`, `load` with bytecode, `debug`, `getfenv`/`setfenv` and `collectgarbage` options that escape are each unavailable or harmless;
     - a script cannot reach the host's files. Show each with a script that tries.
   - **Deterministic budget:**
     - an interrupt hook stops an endless loop;
     - the count at which it stops is **identical across repeated runs** and between debug and release.
     - Find out exactly when Luau calls the interrupt (every instruction? function calls and loop back-edges?) and what the count therefore measures. M3b needs it to be deterministic, not per-instruction.
   - **Memory cap:** a script that allocates without limit is stopped with a catchable error, and the host survives.
   - **Threading:** a `Lua` state can live on a dedicated script thread, and the host can send it events and get actions back. Note whether the `send` feature is needed.
   - **Determinism of results:**
     - the same script with the same inputs and seed gives identical outputs across runs;
     - `math.random` can be replaced by a host-seeded generator;
     - check float formatting and table iteration order. Pairs-order matters if a script iterates a table.
   - **Cost:** the time to load a 200-line script, the cost of a minimal callback, and the release build time and binary size the dependency adds.
3. **CI on all three OSes:** commit, then tell the orchestrator (in your report, or earlier if you finish part (a) first) that the branch is ready to push. **Don't push yourself.** The orchestrator pushes it and opens a draft PR so CI builds it on Windows, Linux and macOS, and passes the results back.
4. **Licences:** run `cargo deny check` with the new dependency tree. List every new crate with its licence. Note anything `deny.toml` would need, but don't change `deny.toml` on this branch beyond what the spike needs to build.
5. **Miri:** say whether the CI Miri job ("engine lock-free pieces") would be affected. It should not be, if it runs only named engine tests. Confirm by reading `ci.yml`.
6. **Write the findings** in `docs/formats/m3b-dependencies.md` **on the part (b) branch** (below), so they survive. Include versions, licences, each proof's result, the costs, the CI result once known, and a recommendation: go, go with conditions, or no-go with the alternative.

## Part (b): the KSP specification (clean room, spec role)

**Worktree:** `local/wt/m3b-t1b`, branch `m3b/t1b-ksp-spec`, `CARGO_TARGET_DIR=E:\patternhaus\target\wt\m3b-t1b`.

### Your role in the clean room
You are the **spec writer**. A *different* agent (T5) will later implement the KSP interpreter from your document alone, never seeing what you saw. So the spec must be complete, precise, and a statement of **facts only**: syntax, types, semantics, units, value ranges, and callback order. It contains no code and no prose copied from elsewhere.

**Allowed source:** Native Instruments' **public KSP reference manual** (NI's own online documentation or the PDF NI publishes), cited by section in the spec. Write every example yourself, never copied from the manual.

**Forbidden:**
- reading any KSP compiler, interpreter, editor or preprocessor source (for example SublimeKSP, KScript Editor, or anything on GitHub that parses KSP);
- reading Kontakt binaries or library files, or decompiling anything;
- copying wording or examples from any source.

### Deliverables
1. **`docs/formats/ksp.md`, the specification:**
   - **The language:**
     - lexical rules and comments;
     - variable kinds and prefixes (`$`, `%`, `~`, `@`, `!`, `?` and `const`), with integer width and overflow, real precision, and array bounds;
     - operators and their precedence;
     - `if`/`else`, `select`/`case`, `while`, functions and `call`, and `wait` and its units.
   - **Callbacks:** when each runs, in what order, which built-ins are allowed in which callback, and the event ids (`$EVENT_ID`, `$EVENT_NOTE`, `$EVENT_VELOCITY` and so on).
   - **The M3b subset:** for every callback and built-in listed in M3b.md ("KSP: the named subset"), give its exact semantics, parameters, units and errors.
     - **Confirm every name in that list against the manual.** Report each one that is wrong, renamed or missing, with what the manual has instead.
   - **`ui_*` controls in the subset:** declaration, parameters, `make_persistent`, `set_control_par`, and the control parameters the M3b controls model can map.
   - **`set_engine_par`:** for the parameters in the subset (volume, pan, tune, filter cutoff and resonance, envelope attack and release), give the value ranges and how they map to real units, as far as the manual states them. Mark each fact "documented" or "inferred".
   - **Unsupported:** a list of everything else (multi scripts, `on pgs_changed`, NKS, the table/XY/waveform controls, file functions, engine parameters with no equivalent), so T5 logs them by name.
2. **`docs/parity/ksp.md`:** one row per callback and built-in in the manual, with a status of planned (the M3b subset) or unsupported. It has a column for T5 to fill later.
3. **Fixtures:** about 20 small KSP scripts that **you write from your own spec**, in `crates/ph-script/tests/fixtures/ksp/`. If `ph-script` does not exist on your branch yet, put them in `docs/formats/ksp-fixtures/` and say so.
   - Each one exercises one subset feature and states its expected events in a header comment, in your own words.
   - Include scripts that use unsupported built-ins, to test the logging.
4. **`docs/formats/m3b-dependencies.md`:** the part (a) findings, as described above.

## Rules
- **No visible windows.** Never launch Kontakt or any app.
- **Build load:** at most 4 compile jobs (`-j 4`), one build at a time, tests with `--test-threads 2`. Coordinate both parts so only one builds at a time.
- **Checks on part (b):** `cargo fmt`, `xtask check` and `cargo deny check` pass. Part (a) needs only to build and test.
- **Commits:** `git commit -s` plus a `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` line. Don't merge or push.

## Report back
- **Part (a):**
  - each proof's result;
  - when the interrupt fires;
  - the costs;
  - the licences;
  - your recommendation;
  - whether the branch is ready to push.
- **Part (b):**
  - the spec's coverage;
  - the name corrections to the M3b subset;
  - the sources cited;
  - the fixture list.
- **The commit lists** for both branches.
