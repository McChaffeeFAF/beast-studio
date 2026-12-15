# KSP fixtures (M3b/T1b, M3b/T5)

Small KSP scripts written for Beast Studio from
[`docs/formats/ksp.md`](../../../../../docs/formats/ksp.md), one feature each.
None is copied or adapted from NI's manual or from any other script.

T1b wrote 01–23 in `docs/formats/ksp-fixtures/` (`ph-script` did not exist yet); M3b/T5
moved them here and added 24–31 (`random()` with `wait()`, an overrun, a sustain pedal, and the
parity rows no other fixture reaches). Each header is a test in `../../ksp_fixtures.rs`, which
checks the exact actions and log lines, and every fixture also plays through the engine in
`ph-engine`'s `tests::m3b_ksp`.

**Header format.** Each file starts with a `{ … }` comment:

- `input:` the MIDI the test plays, as `on N/V @t` (Note On, note N, velocity V, at t),
  `off N @t`, `cc C=V @t`, or `ui $name=V @t`. Times are in milliseconds from the start.
  Unless stated, the instrument has one group named `main` and plays every note.
- `expect:` what the engine must do, in order: `voice N vel V @t` (a voice starts),
  `release N @t`, `tune`, `vol`, `pan` changes, `log "<text>"` (a line in the script log), or
  `logged unsupported <name> line L`.
- **(B)** marks an expectation that rests on a Beast decision in `ksp.md`, not on the manual.
