# File formats and specifications

One page per format Beast Studio reads, writes or defines. The format specs for formats made by
others were written clean-room from public documentation and files the project generates itself
(see the "Clean-room rule" in [`docs/milestones/M3.md`](../milestones/M3.md) and DESIGN §13).

## Beast Studio's own formats

| Page | What it covers |
|---|---|
| [`haus-instrument.md`](haus-instrument.md) | The native Beast Sampler instrument: a folder with `instrument.toml`, `samples/`, `scripts/` and `ui/`, versioned (version 2 since M3b), with the settings, groups, zones, articulations, modulation tables, controls and the script |
| [`haus-skin.md`](haus-skin.md) | An instrument's panel (M3b): `ui/skin.toml`, its widgets, images, image strips and keyboard colours |
| [`script-host.md`](script-host.md) | The script host every script language runs on (M3b): sample time, the lookahead, callbacks, actions, the budget, the sandbox |
| [`luau-api.md`](luau-api.md) | Writing Luau scripts for Beast Sampler instruments (M3b): callbacks, functions, limits, examples |
| [`catalogue.md`](catalogue.md) | The plugin instrument catalogue: one folder per saved plugin set-up (`entry.toml`, `plugin.state`) with a playing guide |
| [`importer-hook.md`](importer-hook.md) | How a separately built importer registers a new instrument format |

## Formats read from other programs

| Page | Format | Used by |
|---|---|---|
| [`sfz.md`](sfz.md) | SFZ instruments | `sampler.import` |
| [`sf2.md`](sf2.md) | SoundFont 2 and SF3 (Ogg-compressed) | `sampler.import` |
| [`dspreset.md`](dspreset.md) | DecentSampler `.dspreset`, `.dsbundle`, `.dslibrary` | `sampler.import` |
| [`exs.md`](exs.md) | EXS24 `.exs` (layout unconfirmed on real files) | `sampler.import` |
| [`flp.md`](flp.md) | FL Studio projects | `file.import_flp` |
| [`ksp.md`](ksp.md) | KSP (Kontakt Script Processor) script text, the M3b subset | the KSP interpreter (M3b/T5); coverage row by row in [`docs/parity/ksp.md`](../parity/ksp.md) |

## Test and tracking documents

| Page | What it covers |
|---|---|
| [`sampler-fixtures.md`](sampler-fixtures.md) | The generated fixtures every instrument importer is tested with, and the shared rules |
| [`flp-corpus-report.md`](flp-corpus-report.md) | The FLP importer's aggregate result over a local corpus (no private files in it) |
| [`fl-behaviour-notes.md`](fl-behaviour-notes.md) | FL Studio behaviour taken from the public manual, with citations |
| [`m2-dependencies.md`](m2-dependencies.md), [`m3-dependencies.md`](m3-dependencies.md), [`m3b-dependencies.md`](m3b-dependencies.md) | The third-party crates each milestone added, with their licences (M3b: the `mlua` + Luau spike) |
| [`crates/ph-script/tests/fixtures/ksp/`](../../crates/ph-script/tests/fixtures/ksp/) | Generated KSP scripts, one subset feature each, with their expected events (moved there by M3b/T5) |

The per-feature coverage of the sampler importers is in [`docs/parity/haus-sampler.md`](../parity/haus-sampler.md), and of the KSP layer in [`docs/parity/ksp.md`](../parity/ksp.md).
Project files (`project.json`, format 3) are described in DESIGN §10.
