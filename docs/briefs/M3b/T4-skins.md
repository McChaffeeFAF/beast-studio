# Brief M3b/T4: Skins

**Repo:** `E:\patternhaus`. Work in the worktree `local/wt/m3b-t4` on branch `m3b/t4-skins`, with `CARGO_TARGET_DIR=E:\patternhaus\target\wt\m3b-t4`. See AGENTS.md "Local layout".

**Read first:**
- `docs/milestones/M3b.md`: all of it, especially the goal's "Skins" point, acceptance criterion 5, and the risk "Skins vs. themes".
- `AGENTS.md`: the contract log, including the M3b T0–T3 rows.
- `docs/formats/haus-instrument.md`: §1 (the `ui/` folder), §4 (`ui = [...]`) and §4.8 (`[[control]]`, bindings).
- **T2's controls work:**
  - `crates/ph-ui/src/controls_ui.rs` (the generic panel, its right-click menu and `sampler.control_set`);
  - `crates/ph-ui/tests/controls.rs` (offscreen tests);
  - `crates/ph-sampler-formats/src/dspreset/ui.rs` (DecentSampler `<ui>` → controls; the raw `<ui>` is still kept in `extra`);
  - `docs/formats/dspreset.md` §5.
- **`crates/ph-ui`:** `sampler_ui.rs`, `sampler_script.rs` (T3's tab and header readout), `widgets.rs`, `paint.rs`, and how the app's offscreen render tests and screenshots work.
- **`DESIGN.md` §8** (declarative skins), and the Neon Slate and Red Line theme code.

**Another agent (T5) is building the KSP interpreter at the same time.** It owns the `ksp` module in `crates/ph-script` and the KSP fixtures. Stay out of those. Turning KSP `ui_*` widgets into controls and skins is **T6**, not yours. Still, make the layout format able to describe them (deliverable 1).

## Deliverables

### 1. The layout format, and its doc
- **The file:** a skin is a declarative layout file under the instrument's `ui/` folder (TOML, like the rest of the format), plus its images. Write `docs/formats/haus-skin.md`, and link it from `haus-instrument.md` §1.
- **What it describes:**
  - the panel size, and a background image;
  - each widget's position and size, and its **control by name** (never by id);
  - the widget kind: knob, slider, menu, button, switch, label, image or keyboard;
  - images, and **image strips** (filmstrip frames, vertical or horizontal, with a frame count);
  - text (font size, colour, alignment);
  - **keyswitch colouring** on an on-screen keyboard;
  - optional hover and pressed images.
- **Rules:**
  - Paths are relative, use forward slashes, contain no `..` and stay inside `ui/`.
  - Image formats: PNG, plus whatever the format already has a decoder for. Each image has a size cap, and so does a skin in total.
  - A missing image, an unknown control name or a bad file is a **load warning**, never a crash. The widget falls back to the app's own widget.
  - The format is versioned, and unknown keys are kept, so a later skin doesn't break an older build.
- **Model:** a `ph-core` type, saved and reopened identically by `sampler.save_native` / `sampler.collect` / `sampler.load` (criterion 6). If this changes the native format, migrate it and add a contract-log row.

### 2. The renderer in `ph-ui`
- **Where:** an instrument with a skin draws it in its instrument window, in place of the generic panel. An instrument without one keeps the generic panel (criterion 5). The skin stays inside the instrument window only; the rest of the app keeps its theme.
- **Widgets:**
  - Knobs and sliders use their image strip, picking the frame from the control's normalised value.
  - Menus, buttons and switches behave as they do in T2's panel: one undo step per move, attributed to the person, and the same right-click menu (reset, automation clip, MIDI learn, help, CC lane).
- **Scaling:** the skin scales to the window, keeping its aspect ratio, and images are filtered sensibly.
- **Textures:** decoded once per load and cached. Nothing is decoded or loaded per frame, and nothing touches the audio thread.
- **Keyswitch colouring:** the skin's keyboard colours keyswitch keys and the playable range, as the instrument's playing guide gives them, and shows the active articulation.
- **Escape hatch:** a "Show generic panel" toggle, so a person can always reach every control.

### 3. DecentSampler `<ui>` drawn from its own images
- From the `<ui>` data the importer keeps, build a skin:
  - the background image;
  - knobs and sliders with their image strips and frame counts;
  - labels with their text, colours and positions;
  - menus and buttons;
  - the keyboard colours from `<keyboard>`/`<color>`, if present.
- Each widget links to the control T2 made for it. The import copies the referenced images into the instrument's `ui/` folder.
- Everything not drawn is listed in the import report (`ui:skin:<element>`).
- Update `docs/formats/dspreset.md` and the parity rows. Generate a fixture (code-generated images only, nothing third-party) that exercises the image strips, labels, a menu and the keyboard colours.

### 4. Agents and skins
- **Every skin control readable and drivable:** driving goes through `get_state { view: controls }` and `sampler.control_set`, which already exist. Make sure each skin widget names a real control, and add one field per control saying whether a skin shows it and where.
- **`snapshot` gains a skin view:** an offscreen render of the instrument's skin as an image, so an agent can see the panel.
- **A command for agents to write a skin:** an agent can write or replace a skin's layout (`sampler.skin_set`, sandboxed to `ui/`, one undo step), with schema and behaviour tests. It does not upload arbitrary images. Agents use images already in `ui/`, or generated ones from a small built-in set (plain knob strip, background), if that is cheap.

### 5. Offscreen render tests
- A generated native skin and the generated DecentSampler `<ui>` render offscreen to **reference images**, in both themes. The skin itself ignores the theme; the window chrome does not.
- Pick a comparison that is stable across Windows, Linux and macOS in CI: an exact match if the rasteriser is deterministic, otherwise a small tolerance. Say which you picked and why.
- **Interaction tests:**
  - dragging a skinned knob changes the control, and undo puts it back;
  - a skinned menu works;
  - a missing image falls back;
  - an instrument without a skin shows the generic panel.

## Rules
- **Additive, migration-safe and documented.** Contract changes get a row in the AGENTS.md contract log. No golden audio render may change.
- **Clean room:** don't read any third-party sampler or DecentSampler code. Use only the public format documentation already cited in `docs/formats/`. Every image in the repository is generated by code, with an entry in PROVENANCE if it is committed.
- **No visible windows:** every UI check is offscreen. Never open the real audio or MIDI device.
- **Build load:** at most 4 compile jobs (`-j 4`), one build at a time. Run tests with `--test-threads 2`.
- **Checks:** `cargo fmt`, `clippy --workspace --all-targets -D warnings`, `test --workspace --no-fail-fast`, `cargo xtask check`, `cargo xtask notices --check`, `cargo deny check` and `cargo xtask golden` all pass. A new image dependency needs `deny.toml` and the notices regenerated.
- **Edits:** never pipe a test's exit status through `grep`. Write multi-line Python edits as script files, not heredocs (heredoc edits have inserted NUL bytes in this repo).
- **Commits:** commit increments with `git commit -s` and a `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` line. Don't merge or push.

## Report back
- each deliverable, with file paths;
- the layout format in brief, and the image-comparison rule you picked;
- the parity rows changed;
- test counts (total and new);
- shared files touched;
- anything in M3b.md that is wrong or underspecified;
- the commit list.
