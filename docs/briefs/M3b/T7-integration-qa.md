# Brief M3b/T7: Integration, QA and release preparation

**Repo:** `E:\patternhaus`. Work in the worktree `local/wt/m3b-t7`, on branch `m3b/t7-qa`, with `CARGO_TARGET_DIR=E:\patternhaus\target\wt\m3b-t7`. Never use the shared `target/`.

**Read first:**
- `AGENTS.md`: every M3b contract-log row (T0–T6).
- `docs/milestones/M3b.md`: every criterion and every owner decision.
- `docs/briefs/M3/T8-integration-qa.md`, and the "Acceptance evidence" section of `docs/milestones/M3.md`. Match that format.
- `docs/parity/haus-sampler.md`, `docs/parity/ksp.md`, `docs/formats/{script-host,luau-api,ksp,haus-skin,haus-instrument,dspreset}.md`.
- `xtask` (perf), `.github/workflows/ci.yml` and `release.yml`, `CHANGELOG.md`, and `docs/releases/v0.3.0-m3.md` as the model.

## Scope

### 1. Timing races (a known class of bug)
The project snapshot that `Studio::handle().project()` returns is published on the bridge thread, a moment after a command commits. Reading it straight after a command can race; this was seen on CI in `skin_agent_tests`, fixed in `c0392e9`.
- Sweep every test that reads `project()`, or engine and script state, straight after a command, and make each one wait on a real condition with a bounded deadline. There is already a `wait_for` helper in several test modules; consolidate them into one shared test helper.
- **T6 reported a product-level case.** A control move that reaches the engine before the audio thread has started the previous plan makes a fresh script instance. The move is folded into the restart, so KSP `on ui_control` does not fire. An agent that applies a script and then moves a control at once can hit this. Decide whether this is a bug: a move the person or agent made should reach the script. If it is, fix it (for example, deliver the pending control moves to the new instance after `init`), and test it without a timing wait.

### 2. Acceptance evidence
Add an "Acceptance evidence (M3b/T7)" section to `docs/milestones/M3b.md`, giving a status for every criterion 1–9: either **met**, by named tests on `main`, or **needs the owner**, with exact steps.
- **Criterion 2:** `assert_no_alloc` with scripts running. Confirm a test really covers this; if not, add one.
- **Criterion 3:** a sandbox test for each reach (files, OS, network, other instruments), for both Luau and KSP.
- **Criterion 5:** reference images, the generic-panel fallback, and the editor test.
- **Criterion 6:** an instrument with a script, controls **and** a skin saves and reopens identically, and a version-1 instrument migrates and renders identically. Add a single test that covers all three together if none exists.
- **Criterion 7** (performance): run `cargo xtask perf --report` on a quiet machine, with nothing else building. The run is the M3 reference project plus a scripted 64-voice instrument. Report the audio-thread load and the script thread's own load separately. T3 found the bench drifts as the machine heats up: run base and head alternately, and report all of the runs. Leave `xtask perf --update` for the owner.
- **Criterion 9** (by hand, owner): write `docs/manual-tests/M3b-owner.md`.
  - Load one of your own Pianobook DecentSampler libraries, use its panel (skin and generic), automate a control, and play a scripted instrument live (the latency readout).
  - Optionally, a Kontakt library through your private importer.
  - Include what to expect, such as non-PNG skin images falling back to the app's own widgets.

### 3. Coverage and parity
- Every M3b command has schema and behaviour tests (the coverage guard).
- Every M3b row in both parity docs has both columns filled.
- `docs/parity/ksp.md`'s counts match the engine; T5's test checks every row name.

### 4. Docs
- **README:** describe controls, Luau scripts, the KSP layer, skins and the script editor accurately and modestly. Mention the importer hook only as a generic feature; nothing private.
- **DESIGN §8:** say what shipped.
- **`docs/formats/README.md`:** index the new format docs.

### 5. Release preparation (don't tag)
- Write `docs/releases/v0.4.0-m3b.md`.
- Add a `[v0.4.0-m3b]` section to `CHANGELOG.md`; `release.yml` reads it.
- Bump the workspace version the way M3 did; check the git history around `v0.3.0-m3`.
- **Never create or push a tag.** The owner gives that OK separately.

### 6. Full checks
Run all of these clean, with your own target dir:
- fmt;
- `clippy -D warnings`;
- `test --workspace --no-fail-fast`;
- `xtask check`, `xtask notices --check` and `xtask golden`;
- `cargo deny check`;
- the KSP fuzzer's long run (`ksp-fuzz`, as CI runs it).

## Rules
- Never open visible windows or real devices.
- At most 4 compile jobs, one build at a time, and `--test-threads 2`.
- No golden render changes. If one must change, stop and report it.
- Edits: never pipe a test's exit status through `grep`. Write multi-line Python edits as script files, not heredocs.
- Commits: `git commit -s` plus `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't merge or push.

## Report back
- each criterion's status;
- the race sweep (how many tests changed) and the verdict on the control-move case;
- the perf numbers;
- the release-prep files;
- anything still needing the owner;
- the commit list.
