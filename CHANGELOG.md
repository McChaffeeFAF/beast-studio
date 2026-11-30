# Changelog

All notable changes to Beast Studio (formerly Patternhaus). Versions follow the milestones in `docs/milestones/`.

## Unreleased

Nothing yet.

## [v0.3.0-m3] - Milestone 3: Beast Sampler

Third milestone release, pre-alpha. This is the release where Patternhaus becomes **Beast Studio**,
and where a person in the UI, or an agent through MCP alone, can load a real multi-sample
instrument from the formats people already own, play any hosted plugin instrument they have set
up, shape its dynamics with controller lanes, and read the tempo and beat grid of audio.

Before this one, `v0.2.0-m2` is tagged first: this release builds on it and its notes come
after it in this file.

### Renamed

- **Patternhaus is now Beast Studio.** The product is Beast Studio, the built-in sampler is
  Beast Sampler (formerly Haus Sampler) and the built-in synth is Beast Synth (formerly Haus
  Synth). The code stays open source (MIT OR Apache-2.0); the name, the mascot and the brand art
  are not under that licence (`brand/`, README "Trademarks and brand assets").
- **Binaries:** the app is `beast-studio` and the command line is `beast-studio-cli`. The
  launchers are `Beast Studio.bat` and `beast-studio.sh`; release zips are named
  `beast-studio-...`.
- **Nothing you set up under the old name is lost:**
  - the settings, agent grants, plugin catalogue and plugin cache folders are **copied** to the
    new `Beast Studio` folders on the first start, and never moved or deleted, so an older build
    keeps working;
  - the `PATTERNHAUS_*` environment variables are still read when the new `BEAST_STUDIO_*` name is
    not set;
  - `beast-studio-cli` tries the new local endpoint first, then the old `patternhaus` one, and
    `patternhaus://` resource addresses are read as aliases for `beast-studio://`;
  - a grant remembered for `patternhaus-cli` carries over to `beast-studio-cli`;
  - existing project folders (`Documents/Patternhaus Projects`, `patternhaus-project`) still open.
- Project files, saved presets (`factory:drums/haus808/...`), the instrument format name and
  plugin-state files keep their old internal names, so old projects open unchanged.

### Added

- **Lyric, the face of Beast Studio (M3/T14):** the mascot's age-11 edition is the app icon (`.exe`,
  window, packaged icons: `brand/icons/`), the splash (beside the wordmark, same timing, skip and
  reduced-motion behaviour) and the About window (with the line that her art and the name are not
  under the code licence). The brand art is all rights reserved and lives only in `brand/`
  (regenerate it with `python brand/build.py`).
  - **Neon Red**, Lyric's theme, is new and is the default for new installs; people who saved
    another theme keep it (a user theme with no `base` still starts from Neon Slate). The wordmark
    is set in Chakra Petch SemiBold (SIL OFL 1.1, `assets/fonts/`, in the notices), used for nothing
    else.
  - **Removed:** the procedural pad-grid mark (`ph_ui::brand::paint_mark`, `paint_logo`, `LIT`) and
    its icon renderer (`ph_ui::icon::rgba`, `ico`, `SIZES`, the `app_icons` writer test), and
    `packaging/icons/` (now `brand/icons/`).
- **Beast Sampler:** a multi-sample instrument for large libraries.
  - **Opens** SFZ, SF2/SF3 soundfonts, DecentSampler (`.dspreset`, `.dsbundle`, `.dslibrary`) and
    EXS24 instruments, each with an import report that lists, in plain words, what was played as
    meant, approximated, skipped or kept for later. Nothing is dropped silently.
  - **Plays** velocity layers and crossfades, round robins (in turn or random, seeded), release
    triggers, keyswitched and controller-switched articulations, loops (forward, ping-pong,
    backward, with crossfades), mono and legato groups with glide that return to a key still
    held, a modulation matrix, filters, envelopes and LFOs per group, built-in effects per group,
    controller start values, and separate outputs per group.
  - **Streams** big libraries from disk: only a short start of each sample is held in memory, so
    a library of a couple of gigabytes opens in well under two seconds.
  - **Saves** in an open, documented native format (a folder with `instrument.toml` and
    `samples/`), with the samples collected into the project if you want it to stand alone.
  - **Sampler window:** a zone map (keys by velocity, drag to move or resize, coloured by group),
    group list, zone inspector, keyboard strip with keyswitch colours, articulation and modulation
    tabs, and the import report. Drop an instrument file, or a folder of samples named with note
    names, on the channel rack to get a channel.
  - **Outputs:** the extra outputs of a sampler instrument can be sent to their own mixer inserts
    (channel menu, or `route_channel` with a `port`).
- **Importer hook:** a documented way for a separately built importer to register more formats
  with no change to Beast Studio (`docs/formats/importer-hook.md`). The importers themselves live
  outside this project.
- **Plugin catalogue:** save a hosted plugin instrument you have set up in its own editor to a
  per-user catalogue with a playing guide (range, keyswitches, controllers), find it again by
  search, and add it to any project, for you or for an agent. `catalogue.probe` listens to a
  plugin and proposes its range and keyswitches when the guide is empty. A Catalogue tab is in the
  browser.
- **Controller lanes:** draw controller curves (CC 0-119 and pitch bend) per channel under the
  piano roll: points, a pencil, a line tool, rubber-band selection, per-segment curve and tension.
  They play on any instrument that follows controllers (a sampler layer on mod wheel, a hosted
  orchestral library on expression) and are imported from and exported to MIDI files.
- **Agents** can do all of it: `sampler.*` commands (import, zones, groups, keyswitches,
  modulation, native save), `cc.*` commands (set, shape a swell or a ramp, list), `catalogue.*`
  commands, a `get_state` view of zones with a playing guide, a `snapshot` of the zone map,
  musical diffs for every change, and the import report as a resource.
- **Analysis:**
  - `analyze` reads the tempo and beat grid of a render, a sample or a clip: BPM with confidence
    and half/double alternatives, where the first beat falls, a guess at the downbeat, drift per
    30-second window, and a comparison with the project tempo;
  - chords can be read per half bar or per beat, so a change inside a bar shows;
  - analysis can run on an imported sample or an audio clip without rendering the project.
- **Export:** Ogg Vorbis (`.ogg`) with a quality setting, next to WAV and FLAC.

### Changed

- **Version 0.3.0.** The crates and the app now report 0.3.0 (they said 0.1.0 through M1 and M2), so the About box, `--version` and the release tag agree.
- **Beat grid** accuracy on real drum material: onsets are placed at the start of the attack, not
  where the energy peaks, so a soft kick no longer reads late; and the drift verdict is judged on
  windows that have real hits, so a drumless breakdown no longer makes a steady track read as
  drifting. Skipped windows are listed with the reason, and a track with too few reliable windows
  reads "unclear".
- `beast-studio-cli run <command>` on a project with hosted plugins no longer starts them for a
  read-only command (such as reading the settings): plugins start only when audio is needed.
  Agent (MCP) sessions and the app are unchanged.
- Project format 3 (instruments, controller lanes); older projects load unchanged.
- `rmcp` is updated to 3.11 (security advisories), and the code builds clean with Rust 1.100.

### Fixed

- **Hosted plugins are now shut down in order when Beast Studio exits.** Closing the app or the
  command line with several plugins loaded (Kontakt 7 in particular) crashed on the way out.
  A rare remaining crash inside Kontakt's own module exit (about 1 render in 16 with ten
  instances) is gone too: Beast Studio ends the process right after the plugins are shut
  down, without running that code, and a late plugin fault can no longer show a Windows crash
  dialog.
- Offline renders (export, agent `render` and `analyze`) bring their plugins up in offline mode,
  and `BEAST_STUDIO_PLUGIN_SETTLE_SECONDS` can give a plugin that loads in the background time to
  finish first.
- Saving right after adding a hosted plugin could leave that plugin's state out of the saved
  project (the engine had not built the plugin yet); saving now makes sure it is running first.
- A plugin's embedded editor window fits its plugin and follows its resizes, and opening one no
  longer deadlocks.

### Quality

- The agent acceptance test builds a part with a keyswitched SFZ instrument and a soundfont drum
  kit through MCP only: the export matches the offline oracle, and `analyze` finds the intended
  key and chords. A second one shapes a sampler's dynamics with a CC1 swell, and undo restores it
  bit for bit.
- Live playback is bit-identical to the offline render for the sampler, including round robins,
  release triggers, legato, streamed playback and multi-out routing through plan swaps, with no
  allocation on the audio thread.
- A generated library of about 2 GB plays a 128-voice stress pattern without an underrun
  (`cargo xtask sampler-stress`).
- 13.69% mean DSP load for the reference project plus a 64-voice streamed piano (48 kHz, 256 frames, all cores, Ryzen 7 7800X3D; 20.7% before taking the test device's prefetch wait off), against a 30% target; four dense controller lanes add about 0.4 points.
- Every importer has generated fixtures that render to a reference and survive a save-as-native
  and reopen, and every importer is fuzzed in CI.

### Known limitations

- Scripts and instrument skins (Luau, KSP, instrument panels) are the next milestone (M3b): they
  are read and kept, and reported as "not run yet". The Beast Sampler as a plugin for other DAWs
  and sandboxed plugins are M4.
- Some library features are read but not played yet: controller-triggered regions, `first` and
  `legato` triggers, key crossfades, multi-point envelopes, group EQ from SFZ, and a few more. The
  full list is in `docs/parity/haus-sampler.md`, "Known gaps (after M3)".
- A hosted plugin's extra output ports are not routed to the mixer yet; only its main output is.
- Encrypted or licence-locked libraries are refused with a plain message, never opened.
- The macOS and Linux builds come from CI; the QA pass on this release ran on Windows.
- The macOS binaries are not signed.

## [v0.2.0-m2] - Milestone 2: Make a Song

Second milestone release, pre-alpha. A person in the UI, or an agent through MCP alone, can
make a full song: arrange sections with automation, use audio loops that follow the tempo,
record and edit audio, slice loops into instruments, play CLAP and VST3 plugins next to the
built-ins from a MIDI keyboard, and bring in an FL Studio project to keep working on it.

### Added

- **Audio clips in the playlist:** drag audio in from Explorer or the browser; trim either
  edge, slip, split, duplicate; fade-in and fade-out handles with four curve shapes; gain,
  reverse, pitch in semitones and cents; waveforms drawn and cached per zoom level. Long files
  stream from disk.
- **Tempo:** per-sample BPM, detected from onsets and editable; three stretch modes per clip
  (Resample, Stretch with Signalsmith Stretch (MIT), Slice at transients); Fit to tempo in one
  step; tempo-synced clips follow tempo automation.
- **Audio editor and slicer:** an Edison-style editor (select, cut, copy, paste, trim,
  normalise, fades, reverse, silence, gain, de-click) that never overwrites a file and undoes
  in one step; transient detection with a sensitivity setting, markers you can move, and a
  sliced Sampler instrument with a pattern that replays the loop.
- **Automation:** automation clips on any instrument, effect, plugin, mixer, channel, send or
  tempo parameter, with linear, hold, smooth and S-curve points; "Create automation clip" from
  any knob; recording automation from knob moves; sample-accurate in the engine.
- **Recording:** arm an input for a track or a Sampler channel, monitor through the mixer
  with a latency readout, count-in and punch over the loop region; every take is a new WAV in
  `samples/` with latency compensation that keeps the whole file.
- **MIDI:** a MIDI keyboard plays the selected channel (hot-plug), with mod wheel, pitch bend
  and pressure; record notes into a pattern; MIDI learn on any knob, saved per user.
- **Plugins:** CLAP and VST3 instruments and effects in-process, a scanner with a cache and a
  blocklist (each file scanned in a helper process), plugin editors embedded on Windows and
  floating elsewhere, a generic parameter view, state saved with the project, and a crash
  guard that silences a crashing plugin and marks it *isolate* while the session keeps
  running. `beast-studio-cli plugin-scan --report` writes a compatibility report.
- **Effects:** multiband compressor, gate/expander, convolution reverb with generated impulse
  responses, chorus, flanger, phaser, bitcrusher, stereo tools, and a spectrum / loudness /
  phase analyser whose window shows its own slot.
- **FL Studio import:** open a `.flp` (or drop it) as a new Beast Studio project with an import
  report: channels, patterns and notes, the playlist (pattern, audio and automation clips),
  mixer routing and levels, tempo; native FL plugins map to built-ins or labelled placeholders
  that keep their data. Written clean-room from a public-facts spec (`docs/formats/flp.md`).
- **Agents:** every M2 command is reachable over MCP, JSON-RPC and the CLI, with M2 tools for
  audio clips, fit to tempo, automation and plugins; `render { listen: true }` returns a short
  WAV excerpt; reference-track comparison (`analyze { what: ["reference"] }`); agent preview
  mode, where a batch shows as ghost notes and clips you accept or reject.
- **UI:** CJK names render with the system's CJK fonts; new channels and patterns take theme
  colours clear of the agent colour; finer grid lines are easier to see; the app carries
  its icon.

### Changed

- Project format 2 (audio clips, automation clips, the sample registry); format 1 projects
  load unchanged.
- `file.import_flp` places imports in `Documents\Beast Studio Projects\<name>` by default, or
  next to the FL project on request.

### Fixed

- Agent renders (`render`, `analyze`, `snapshot`) now include plugin instruments and effects;
  they rendered silent there before.

### Quality

- The M2 acceptance test builds a 32-bar song through MCP only (intro, build and drop, a
  filter sweep and a volume ride, a loop fitted to tempo, a slice instrument, the test CLAP
  plugin, a multiband compressor and a convolution reverb): the export is bit-identical to the
  offline render, -11.95 LUFS, -1.01 dBTP.
- Live playback is bit-identical to the offline render with audio clips, automation, the test
  plugins and an armed recording input, with no allocation on the audio thread.
- 10.97% mean DSP load for the reference project plus 8 stretched clips and 4 automation clips
  (48 kHz, 256 frames, all cores, Ryzen 7 7800X3D), against a 25% target.

### Known limitations

- Warp markers are not in M2. WASAPI exclusive mode is not available (the ASIO build covers
  exclusive access). macOS VST3 bundle loading and plugin editors on macOS and Linux are not
  done; out-of-process plugin isolation is M4.
- CJK text needs CJK fonts installed on the system (no CJK font is bundled).
- Recording inputs must run at the engine's sample rate; MIDI mappings follow project object
  ids.
- Agent proposals are not saved with the project; ghosts are drawn for notes and clips only.

### Also since v0.1.0-m1 (milestone 1 follow-ups)

#### Added
- **Drag and drop from the OS (M1/T9):** drop audio (WAV, AIFF, FLAC, MP3, OGG) on the channel rack or playlist to get one Sampler channel per file (one undo step), or on a channel row to replace its sample; drop .mid on the playlist or piano roll to import it; drop a folder on the browser to add a library folder (remembered); drop a project folder or project.json to open it (asking first when there are unsaved changes). The target lights up and the hint bar says what will happen; unsupported files are skipped with a notice naming them.
- `sample.import` command and `Host::import_file`: dropped audio is validated by decoding and copied into the project's `samples/` folder (name kept, " (2)" on a clash, identical files reused). The human may import from any path; agents only from the project and library folders.
- `file.import_midi` and `file.open` accept any absolute path from the human (agents stay confined).

#### Changed
- **The visual pass (M1/T8):** a neon-cyberpunk look in two themes, Neon Slate (default) and
  Red Line, switchable live; user themes load from the config folder (`docs/theming.md`).
  The old Dark and Light themes are removed.
  - Bundled OFL fonts (Barlow Condensed, Barlow, Share Tech Mono) replace egui's default
    fonts; one self-drawn vector icon set; knobs with value arcs and glow, recessed faders,
    gradient meters with held peaks and clip LEDs, hardware-style step pads, LCD readouts.
  - A new top bar (wordmark, menus, PAT/SONG, transport, tempo and bar-beat-tick LCDs, a
    scope, DSP and RAM, the agent badge), a customisable toolbar, browser tabs and search with
    a sample preview, new mixer strips, a hint bar, right-click menus on every control and an
    options menu on every window.
  - Motion on UI time only (pad flashes, meter fall-off, playhead trail, focus glow, knob
    easing, toasts), with a reduce-motion setting.
  - The piano roll and playlist snap and draw down to 1/64 (musical snap names, five grid
    tiers, a minimum drawn size and click target for tiny notes, zoom presets with keys).
  - A loading screen, an app icon (`packaging/icons`), a new window title and About box.
- `get_state` has a `ui` view: the hint the UI is showing.

## [v0.1.0-m1] - Milestone 1: Make a Beat

First milestone release, pre-alpha. A person in the UI, or an agent through MCP alone, can
start a project, load drums and a synth, program steps and piano-roll notes, mix with
built-in effects, arrange patterns in the playlist, hear it live, save, reopen, and export
WAV or FLAC.

### Added
- **Model and commands:**
  - the project model with patches, per-author history and transactions, and a co-editing queue;
  - about 90 commands shared by the UI, CLI, JSON-RPC and MCP;
  - the project folder format (`project.json`, v1);
  - MIDI import and export.
- **Engine:**
  - a general node graph on a multicore work-stealing pool;
  - lock-free plan swaps, with retired plans freed off the audio thread;
  - an offline render that is the test oracle;
  - a per-node CPU meter, overload shedding, and FTZ/DAZ;
  - WASAPI, CoreAudio and ALSA through cpal;
  - a browser preview voice, `Engine::audition`.
- **Instruments:** Sampler (one-shot and loop, choke groups) and Haus Synth with factory presets.
- **Effects:** EQ, compressor with sidechain, limiter, reverb, delay, filter, saturator.
- **Agent interface:**
  - an MCP server (`patternhaus-cli mcp`), JSON-RPC, and a CLI;
  - scopes and grants, and a live connection list;
  - analysis: LUFS, peak, spectrum, onsets, key and chords, clashes, masking, mix health;
  - PNG snapshots: spectrogram, waveform, piano roll, playlist.
- **UI:**
  - an FL-style floating workspace (egui): browser, channel rack, step sequencer, piano roll, playlist, mixer, history, agents;
  - FL-compatible shortcuts and a remappable keymap;
  - dark and light themes (replaced in T8 by Neon Slate and Red Line);
  - Help → About with licence notices.
- **Factory content:** a generated drum kit and Haus Synth presets, with provenance.
- **Quality:**
  - golden renders (`tests/projects`, `tests/golden`, `cargo xtask golden`);
  - real-time vs offline oracle tests and `assert_no_alloc` stress tests;
  - Miri and loom checks of the lock-free engine code;
  - the M1 acceptance test, an agent over MCP only;
  - command coverage guards;
  - a perf baseline and `cargo xtask perf`.
- **Release:** nightly builds from `main` and tagged releases for Windows, Linux and macOS
  (zip with `ph-app`, `patternhaus-cli`, assets, notices and a launcher).

### Behaviour matched to FL Studio (public manual)
- Channel volume: 100% = 0 dB, and the 78% default = -5.2 dB.
- Channel pan uses FL's default Circular law, -3 dB at centre.
- What the manual leaves open is in `docs/parity/owner-checks.md`.

### Licensing
- MIT OR Apache-2.0. The dependency policy is in `deny.toml` and the notices in `THIRD_PARTY_NOTICES.md`.
- Exceptions:
  - MPL-2.0 for the unmodified symphonia decoders;
  - OFL-1.1 and the Ubuntu Font Licence for egui's bundled fonts;
  - Unlicense for midly;
  - BSD-1-Clause for assert_no_alloc.
- This release ships the non-ASIO build. The GPLv3 ASIO build is documented in `docs/building-asio.md`.

### Known limitations
- Pre-alpha: expect breakage, and the project format may still change, with migrations.
- No plugin hosting yet (CLAP/VST3 in M2), no MIDI controller input (M2), and no agent preview mode (M2).
- The macOS binaries are not signed.
