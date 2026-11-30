# Beast Studio

*Formerly Patternhaus.* Lyric, the third of the Fluffy Beast Productions sisters, is Beast Studio's mascot, and her theme is Neon Red. Beast Studio is part of the Fluffy Beast Productions family, alongside Beast Karaoke and Beast DJ.

An open-source, pattern-based digital audio workstation in Rust, in the workflow tradition of FL Studio. AI agents can drive every part of it.

> **Status: pre-alpha.** Milestone 1, "make a beat", is released (`v0.1.0-m1`, see [CHANGELOG.md](CHANGELOG.md)). Milestone 2, "make a song" (automation, audio clips and recording, plugin hosting, FLP import), and milestone 3, the Beast Sampler, are built and tested; their tags (`v0.2.0-m2`, then `v0.3.0-m3`) wait for the owner's hands-on checks. You can program drums and a synth, play multi-sample instruments, host CLAP and VST3 plugins, mix with the built-in effects, arrange, play live, save, and export WAV, FLAC or Ogg, by hand or through an AI agent. Expect rough edges.

## Editions

The code is free and open source (MIT OR Apache-2.0), and anyone can build it. A paid, ready-to-run Beast Studio build and paid content add-ons will be sold on Steam by Fluffy Beast Productions. The name, the mascot and the brand art are not part of the open-source licence (see [Trademarks and brand assets](#trademarks-and-brand-assets)).

## Install and run

**Prebuilt builds.** Download a zip for Windows, Linux or macOS:
- from the [`nightly`](https://github.com/McChaffeeFAF/beast-studio/releases/tag/nightly) pre-release, rebuilt on every push to `main`;
- or from a milestone [release](https://github.com/McChaffeeFAF/beast-studio/releases).

Unzip it anywhere. Each zip holds `beast-studio`, `beast-studio-cli`, the factory `assets/`, the
licences, `THIRD_PARTY_NOTICES.md` and a short README.

- **Windows:** run `Beast Studio.bat [project_dir]`, the launcher. Without an argument it opens
  `Documents\Beast Studio Projects\first` (an existing `Documents\Patternhaus Projects\first`
  from an earlier version is still opened).
- **Linux/macOS:** run `./beast-studio.sh [project_dir]`. The macOS binaries are unsigned; allow
  them in System Settings → Privacy & Security.
- **Or run `beast-studio` directly:**
  `beast-studio [project_dir] [--buffer 256] [--silent] [--demo-agent] [--assets DIR]`.
  A project is a folder holding `project.json`; a new folder is fine.

**From source** (Rust stable):

```bash
cargo run --release -p ph-app -- path/to/project
```

(`ph-app` is the crate; it builds the `beast-studio` binary.)

**Let an agent drive it (MCP).** `beast-studio-cli` speaks MCP over stdio:

```bash
beast-studio-cli mcp --headless --project path/to/project   # its own studio, no audio device
beast-studio-cli mcp --connect                              # attach to the running Beast Studio
claude mcp add beast-studio -- /path/to/beast-studio-cli mcp --connect   # e.g. for Claude Code
```

The agent sees the same commands as the UI (`list_commands`, `run`, `get_state`, ...). It can
`render` and `analyze` the result, and `snapshot` returns PNG images. `beast-studio-cli --help`
lists the shell commands (`run`, `render`, `analyze`, `snapshot`, `commands`).

## Settings, environment variables and names from before the rename

Beast Studio was called Patternhaus until 2026-11-27. Nothing you set up under the old name is lost:

| What | Now | Still works |
|---|---|---|
| Settings, agent grants, catalogue, plugin cache | `%APPDATA%\Beast Studio` and `%LOCALAPPDATA%\Beast Studio`; on Linux `~/.config/beast-studio`, `~/.local/share/Beast Studio`, `~/.cache/beast-studio`; on macOS the same places under `Library/` | The old `Patternhaus` folders are **copied** once, on the first start, if the new one does not exist. They are never moved or deleted, so an older build keeps working. |
| Environment variables | `BEAST_STUDIO_ASSETS`, `BEAST_STUDIO_CATALOGUE`, `BEAST_STUDIO_CJK_FONT`, `BEAST_STUDIO_CRASH_LOG`, `BEAST_STUDIO_PLUGIN_SCAN`, `BEAST_STUDIO_PLUGIN_SETTLE_SECONDS` | The same names with the `PATTERNHAUS_` prefix are read when the new one is not set. |
| Local endpoint for agents | `\\.\pipe\beast-studio-<user>`, or `$XDG_RUNTIME_DIR/beast-studio.sock` | `beast-studio-cli` tries it first, then the old `patternhaus-<user>` pipe or `patternhaus.sock`. |
| MCP server and resources | server `beast-studio`, resources such as `beast-studio://events` | `patternhaus://...` URIs are read as aliases. |
| Default project folders | `Documents/Beast Studio Projects`, `./beast-studio-project` | Existing folders still open; the launchers and the CLI fall back to the old ones when only those exist. |

## Beast Sampler and the plugin catalogue

What milestone 3 added, as it works today (the details are in [docs/milestones/M3.md](docs/milestones/M3.md)):

- **Beast Sampler** plays real multi-sample libraries. It opens SFZ, SF2/SF3, DecentSampler and EXS24 instruments, with an import report that lists what was approximated, skipped or kept for later. It streams big libraries from disk, and plays velocity layers, round robins, release triggers, keyswitched articulations, loops, mono and legato groups, a modulation matrix, per-group effects and separate outputs. Instruments are saved in an open native format ([docs/formats/haus-instrument.md](docs/formats/haus-instrument.md)).
- **Not yet:** scripts (Luau and Kontakt-style scripting) and instrument skins are milestone 3b, so libraries that depend on them play without their scripted behaviour; the report says so. Every format's per-feature coverage, and what is still missing, is in [docs/parity/haus-sampler.md](docs/parity/haus-sampler.md). Encrypted or licence-locked libraries are refused, never opened.
- **Importer hook:** more formats can be added by a separately built importer, with no change to Beast Studio ([docs/formats/importer-hook.md](docs/formats/importer-hook.md)).
- **Plugin catalogue:** a hosted plugin instrument you have set up in its own editor can be saved with a playing guide (range, keyswitches, controllers), found by search and added to any project, by you or by an agent ([docs/formats/catalogue.md](docs/formats/catalogue.md)). The plugin's state is stored as the plugin gave it, never parsed.
- **Controller lanes** (CC 0-119 and pitch bend) under the piano roll shape dynamics on a sampler or a hosted plugin, and round-trip through MIDI files.
- **For agents:** `sampler.*`, `catalogue.*` and `cc.*` commands, a zones view with a playing guide, a zone-map snapshot, and `analyze` for the tempo and beat grid of a render, a sample or a clip.

## Developing

Start with [AGENTS.md](AGENTS.md). Before a PR, run:

```bash
cargo fmt --all && cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace && cargo xtask check && cargo deny check
```

Other repository tasks:
- `cargo xtask golden [--update]`: the golden renders;
- `cargo xtask perf`: the performance gate on the reference machine (`--report` only prints);
- `cargo xtask sampler-stress`: the streaming stress test over a generated library of about 2 GB;
- `cargo xtask notices`: regenerates the third-party notices.

## What it will be

- **Pattern workflow:** channel rack, step sequencer, piano roll, playlist and mixer, plus modular routing, an audio editor, live performance mode, and slicing and time-stretch.
- **Agent-drivable:** every action in the app is a command. The UI, a CLI, a JSON-RPC channel and an MCP server all use the same commands. Agents can edit live alongside you, with per-author undo. They can also "hear" the result through loudness, spectrum, key and chord analysis, and spectrogram images.
- **Beast Sampler:** a deep multi-sample instrument (built in milestone 3; scripts and skins follow in 3b). It opens SFZ, SF2/SF3, DecentSampler and EXS instruments, saves them in an open native format, and takes more formats through a documented importer hook. It does not circumvent encrypted or licence-locked libraries.
- **Plugins:** CLAP and VST3 are hosted in-process today (with a crash guard and a catalogue of set-up instruments); AU and LV2, sandboxed plugins and a 32-bit bridge come later.
- **Real-time safe engine:** multicore, with 64-bit summing on the master, and an offline renderer that serves as the test oracle.

See [docs/DESIGN.md](docs/DESIGN.md) for the full design and milestones.

## Clean-room policy

Beast Studio is implemented from public specifications, documentation and observed behaviour. It contains no code, samples, skins or presets from FL Studio, Kontakt or any other proprietary product, and no disassembly of their binaries. "FL Studio" and "Kontakt" are trademarks of their owners, mentioned only to describe compatibility and workflow. Beast Studio is not affiliated with Image-Line or Native Instruments.

## Trademarks and brand assets

"Beast Studio", "Beast Sampler", the Lyric character and the Fluffy Beast Productions names and art are not licensed under MIT or Apache-2.0. The licences cover the source code only. A fork must use a different name and must not use the brand art. The brand assets (Lyric's art, the app icon, the splash and About pictures) live in [`brand/`](brand/) under [their own licence](brand/LICENSE-BRAND.md), all rights reserved. The Chakra Petch wordmark font is separate: it is SIL OFL 1.1 and sits in `assets/fonts/`.

## Contributing

Issues are open now. Pull requests will be accepted after milestone 1, once the architecture has settled. Commits must be signed off under the [DCO](https://developercertificate.org/).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option. Optional builds with ASIO support are distributed under GPLv3 because of the ASIO SDK's licence (see the design doc, section 11).

Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in this work is dual-licensed as above, without any additional terms or conditions.
