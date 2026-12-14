# M3b dependencies: `mlua` + Luau (spike M3b/T1a)

Status: **M3b/T1a spike, 2026-12-14. CI on Linux and macOS: pending** (the orchestrator pushes
the spike branch and records the result here). The spike lives on the throwaway branch
`m3b/t1a-luau-spike` (commits `e702e58`, `e535339`, `83d87cc`), crate `tools/luau-spike`; it is never
merged. This page keeps its findings.

The question: can Beast Studio embed Luau through `mlua` (feature `luau`) on all three CI
operating systems, within `deny.toml`, with the controls M3b contract 1 needs?

## Versions and licences

| crate | version | licence | `deny.toml` | new to `Cargo.lock`? | notes |
|---|---|---|---|---|---|
| `mlua` | 0.12.3 | MIT | allowed | yes | features used: `luau` only (no `send`, no `vendored` needed: Luau is always built from source) |
| `mlua-sys` | 0.14.0 | MIT | allowed | yes | FFI layer |
| `luau0-src` | 0.24.1+luau748 | MIT | allowed | yes | vendors Luau 0.748 C++ sources (VM, compiler, AST); its LICENSE carries the Roblox and Lua.org (PUC-Rio) copyright lines; built by `cc` |
| `bstr` | 1.14.0 | MIT OR Apache-2.0 | allowed | yes | |
| `maybe-dangling` | 0.1.2 | Zlib OR MIT OR Apache-2.0 | allowed | yes | |
| others pulled by mlua (`parking_lot`, `num-traits`, `rustc-hash`, `either`, `libc`, `cc`, `memchr`, …) | as locked | MIT/Apache family | allowed | no | already in the tree |

- `cargo deny check licenses bans sources`: **ok** with the spike tree. `deny.toml` needs
  **no change** for these crates.
- `cargo deny check advisories` **fails, before and after the spike**: three
  `serde_json 1.0.152` advisories (RUSTSEC-2026-0649, -0650, -0659) and yanked
  `pin-project-lite`, `serde`, `serde_core`, `serde_derive`. They are in the base tree at
  `7ad3c0f` (checked by running the same command without the spike), unrelated to Luau, so the
  CI licences job is red on any branch until the lock file is updated. That is outside T1.
- `THIRD_PARTY_NOTICES.md` was regenerated on the spike branch (`cargo xtask notices`); the
  real `ph-script` change must do the same.

## Proofs (each is a test in `tools/luau-spike/tests/`)

All pass on Windows in debug **and** release (`--test-threads 2`); 31 tests plus one
`compile_fail` doctest. Exact numbers are asserted, so the Linux and macOS CI runs must
reproduce them; a mismatch there is a finding, not a test to loosen.

### Sandbox (`sandbox.rs`)

| Check | Result |
|---|---|
| Sandbox mode on (`Lua::sandbox(true)`) | yes: library tables and the string metatable are read-only; a script's globals go to its own proxy table |
| `io` | absent in Luau |
| `os` | only `clock`, `date`, `difftime`, `time` (no `execute`, `remove`, `getenv`, …); harmless but wall-clock, so the host removes it |
| **`require`** | **open by default.** mlua installs a filesystem `require` (`FsRequirer`) that survives `sandbox(true)`: a test reads a host file through it. The host must remove it **before** switching the sandbox on (after, the read-only proxy still reaches the original through `__index`). |
| `load` with bytecode, script side | Luau has no `load`, `dofile`, `loadfile` or `string.dump`; mlua's `loadstring` compiles text only and refuses real bytecode |
| **bytecode, host side** | **`Lua::load` auto-detects Luau bytecode and runs it.** The host must load script text with `ChunkMode::Text`; the test shows the same bytes are then refused |
| `debug` | only `info` and `traceback` |
| `getfenv`/`setfenv` | harmless (they cannot reach the shared libraries or the host) but they switch off Luau's fast-environment optimisations; removed |
| `collectgarbage` | sandboxed: only `"count"` works; removed (its number is not deterministic output) |
| host files by any route | `io.open`, `os.remove`, `require`, `loadstring`, `dofile`, `loadfile`, `getfenv` all fail; the file is untouched |

| `gcinfo` | returns the heap size in KB (not deterministic output); removed |
| `print` | writes to the host process's stdout; removed (M3b gives scripts a log instead) |
| `tostring` of a table or function | shows its address (`table: 0x…`), which differs between runs; kept, but such text must never reach the oracle (T3 may wrap `tostring` to print a stable name) |

Removed before `sandbox(true)`: `require`, `loadstring`, `os`, `collectgarbage`, `getfenv`,
`setfenv`, `gcinfo`, `print`; `math.randomseed` (see determinism).

**Global names after hardening** (`globals.rs` asserts this exact list, so a Luau upgrade that
adds a global fails until the sandbox is reviewed): `_G _VERSION assert bit32 buffer
coroutine debug error getmetatable ipairs math newproxy next pairs pcall rawequal rawget rawlen
rawset select setmetatable string table tonumber tostring type typeof unpack utf8 vector
xpcall`, plus the spike's host function `emit`.

### Deterministic budget (`budget.rs`)

**When Luau calls the interrupt** (Luau 0.748, `VM/src/lvmexecute.cpp`): on the opcodes
`CALL`, `CALLFB`, `RETURN`, `FORNLOOP` (numeric `for` back-edge), `FORGLOOP` (generic `for`
back-edge), `JUMPBACK` (`while`/`repeat` back-edge), `JUMPX` (long jumps) and `FASTPCALL`;
and once per step of string pattern matching (`lstrlib.cpp`). The garbage collector also calls
it, with a non-negative argument that mlua ignores. So **the count measures calls, returns and
loop iterations, not instructions.** Measured:

| Script | Interrupts |
|---|---|
| empty chunk | 1 (its `RETURN`) |
| 1000 straight-line statements | 1 |
| `for i = 1, 100 do end` | 101 |
| `while` × 100 | 101 |
| a Lua function called 100 times | 301 (call + return + loop) |
| a host (Rust) function called 100 times | 201 |
| `math.floor`/`math.abs` × 100 (FASTCALL builtins) | 101: builtins cost nothing |
| `ipairs` over 10 items | 13 |
| `gsub` over 100 characters | 105 |
| a realistic callback (fib(15), a 200-item sort with comparator, `format`, `gmatch`) | 5681 |

- **Identical across runs and between debug and release**, asserted. (Note: the workspace's
  dev profile builds dependencies at `opt-level = 3`, so the C++ VM is optimised in both; the
  count depends on bytecode only, not on C++ optimisation.)
- **The compiler's optimisation level changes the count**: a small function called 100 times
  costs 301 at levels 0 and 1, but 101 at level 2 (inlined). The host pins level 1. **The Luau
  version and the optimisation level are part of the determinism contract**: upgrading Luau
  can change every budget.
- An endless loop under a budget of 10 000 stops on interrupt **10 001**, every run; the
  script's own progress at the stop is identical too (2500 `emit`s for a 2-interrupt loop).
  The host survives and the state is reusable; the partial output is dropped.
- `pcall` cannot swallow the budget: once over, every later interrupt raises again, so the
  enclosing loop stops outside the `pcall` (tested with plain Luau `pcall`).
- **The budget bounds work only together with the memory cap.** One interrupt can cover an
  arbitrarily large builtin call; measured for `string.rep` (64 MB is one interrupt). Other
  builtins that loop in C (`table.concat`, `table.sort` without a comparator) were not
  measured; T3 should check them. The memory cap is what stops a huge `string.rep`.
  **Measured in T3** (`ph-script` `c_loops_cost_one_point`, Luau 0.748, level 1):
  `table.concat` of 1000 strings and a comparator-less `table.sort` of 1000 cost **1** point
  each, `string.rep('x', 1e6)` 2; a `table.sort` with a Luau comparator costs over 10 000
  (one call per comparison). So C loops are bounded by their input size, which the memory cap
  bounds: the worst a callback can do inside the budget is sort or join what fits in 16 MiB.

**Consequence for M3b contract 1:** it says the budget is "counted in Luau instructions".
It is counted in **interrupt points** (calls, returns, back-edges, pattern steps). That is
deterministic, which is what the contract needs, but the wording and the budget sizes should
say "interrupt points", and the contract should name the pinned Luau version and optimisation
level.

### Memory cap (`memory.rs`)

- `Lua::set_memory_limit` stops unbounded table growth, one huge `string.rep`, and string
  doubling with `Error::MemoryError`; the host catches it, collects, and runs further scripts in
  the same state.
- **A script can swallow a memory error**: Luau's `pcall` returns `false, "not enough memory"`,
  and so does `coroutine.resume`. A host `pcall` that re-raises memory and budget errors was
  tried (`Sandbox::with_options(.., true)`); it closes `pcall` but **not** `coroutine.resume`,
  so it is **not recommended**. Swallowing is harmless: the refused allocation never happens,
  the cap still holds, and the sticky budget still ends the callback. T3 should report "memory
  cap reached" from the error when it reaches the host, and otherwise rely on the cap and the
  budget. **Done in T3:** a memory error that reaches the host stops the script for good
  ("the script is stopped (…); the instrument plays unscripted"); one swallowed by `pcall`
  leaves the cap in force (`runaway_memory_stops_the_script_for_good`).

### Threading (`threading.rs`)

- A Luau state created, used and dropped on a dedicated script thread receives events over a
  channel and sends actions back; same seed, same output. **The `send` feature is not
  needed**; without it `Lua` is `!Send`, proved by a `compile_fail` doctest, so the state can
  never be moved by accident.
- A coroutine yield inside `pcall` (Luau's, or a Rust-implemented one) suspends and resumes
  correctly with mlua 0.12.3, so `wait` built on coroutine yields works inside protected calls.

### Determinism of results (`determinism.rs`)

- Same script, inputs and seed → identical output over repeated runs; a different seed
  differs.
- `math.random` is replaced by a host SplitMix64 generator seeded per render (before
  `sandbox(true)`); `math.randomseed` is removed. (Luau's own `math.random` is seeded from the
  time at start-up, so it must be replaced or reseeded.)
- **Float formatting:** `tostring` uses Luau's own shortest round-trip printer (`0.1`,
  `0.30000000000000004`, `1e+300`, `-0`, `inf`, `nan`); `string.format` goes through the C
  library's `snprintf` (`%.3f`, `%g`, `%.17g`, `%5.1f` of 2.25 → `  2.2`). Asserted on
  Windows; CI checks glibc and macOS.
- **`pairs` order:** stable across runs for string and number keys (Luau hashes strings
  without a random seed); asserted. **For table or function keys the order follows their
  addresses and changed between runs in the same process**, so scripts must not depend on
  `pairs` order over such keys. T3 should document this, or offer an ordered iteration helper.

## Costs (Windows 11, release, this machine)

| Measure | Result |
|---|---|
| New sandboxed state (create, strip, seed, sandbox, interrupt, cap) | ~90–100 µs |
| Load a 200-line script (compile + run top level, fresh state) | ~300 µs best, ~325 µs mean |
| Minimal callback from the host (`Function::call`, no arguments) | ~55 ns |
| Same with budget reset and action drain | ~65–70 ns |
| `on_note(n, v)` that calls one host function | ~135–145 ns |
| `on_note` of the 200-line script (a helper with a loop and a host call) | ~300–310 ns |
| Release build of the mlua chain from cold (`-j 4`, includes compiling Luau's C++) | ~48 s |
| Binary size added (`size-probe` built with and without the dependency) | +1.62 MB (137 728 → 1 756 160 bytes, `debug = "line-tables-only"`) |

## Miri and loom

The Miri job runs `cargo miri test -p ph-engine --lib rt_miri`, and loom runs
`cargo test -p ph-engine --lib --release loom_models` (`.github/workflows/ci.yml`). Neither
builds `tools/luau-spike`, so **the spike does not affect them**. Condition for later:
`ph-script` sits in the "pure data / interfaces" layer, below `ph-engine`. If `ph-engine` ever
depends on it, both jobs will compile `luau0-src` (C++, which Miri cannot interpret); they stay
valid only while the `rt_miri` and `loom_models` tests never enter the Luau VM, and the build
step must keep working under Miri's target configuration. Keeping the Luau dependency out of
`ph-engine`'s graph avoids the question.

## CI

Pending: the orchestrator pushes `m3b/t1a-luau-spike` to a draft PR so Windows, Linux and macOS
build Luau and run the 31 tests. Expected red regardless: the licences job (advisories,
above).

## Recommendation

**Go, with conditions** (for T3, `ph-script`):

1. `mlua = { version = "0.12", features = ["luau"] }`, no `send`; the Lua state lives on the
   script thread.
2. Before `sandbox(true)`: remove `require`, `loadstring`, `os`, `collectgarbage`, `gcinfo`, `print`, `getfenv`,
   `setfenv`, `math.randomseed`; install the seeded `math.random`.
3. Load every script with `ChunkMode::Text`.
4. Budget by `set_interrupt`, counting interrupt points with a sticky "over budget" error;
   pin the Luau version and compiler optimisation level, and reword contract 1 accordingly.
5. Per-instrument `set_memory_limit`; treat the cap and the budget together as the runaway
   guard; do not rely on catching every memory error.
6. Document that `pairs` order over table/function keys is not deterministic.
7. Regenerate `THIRD_PARTY_NOTICES.md`; no `deny.toml` change.
8. Before T3 builds on it: the CI result on Linux and macOS (C++ build, the asserted counts,
   float strings and `pairs` order).
