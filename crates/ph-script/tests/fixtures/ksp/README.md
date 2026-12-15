# KSP fixtures (M3b/T1b)

Small KSP scripts written for Beast Studio from [`../ksp.md`](../ksp.md), one feature each.
None is copied or adapted from NI's manual or from any other script.

They live here because `ph-script` does not exist on the T1b branch; M3b/T5 moves them to
`crates/ph-script/tests/fixtures/ksp/` and turns each header into a test.

**Header format.** Each file starts with a `{ … }` comment:

- `input:` the MIDI the test plays, as `on N/V @t` (Note On, note N, velocity V, at t),
  `off N @t`, `cc C=V @t`, or `ui $name=V @t`. Times are in milliseconds from the start.
  Unless stated, the instrument has one group named `main` and plays every note.
- `expect:` what the engine must do, in order: `voice N vel V @t` (a voice starts),
  `release N @t`, `tune`, `vol`, `pan` changes, `log "<text>"` (a line in the script log), or
  `logged unsupported <name> line L`.
- **(B)** marks an expectation that rests on a Beast decision in `ksp.md`, not on the manual.
