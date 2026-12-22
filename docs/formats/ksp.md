# KSP (Kontakt Script Processor): language specification for the M3b interpreter

**Status:** M3b/T1b, first edition (2026-12-14). Written by the clean-room **spec role** for
the KSP interpreter (M3b/T5). T5 implements from this document alone.

**Clean-room statement.** Every fact here comes from Native Instruments' public KSP reference
manual, cited by chapter and printed page. No KSP compiler, interpreter, editor or
preprocessor source was read (SublimeKSP, KScript Editor or any other), no Kontakt binary or
library file was opened, and nothing was decompiled. The wording is ours, and every example
in this document and in the fixtures was written for this project; none is copied from the
manual.

**Sources.**

- **[K8]** *KSP Reference Manual*, Kontakt 8, "Software version: 8.0 (9/2024)", the PDF NI
  publishes at
  `https://www.native-instruments.com/fileadmin/ni_media/downloads/manuals/kontakt/Kontakt_8_KSP_Reference_Manual-en_260924.pdf`.
  The main source. "K8 p. N" is the page number printed in the manual (not the PDF index).
- **[K6.7]** *KSP Reference Manual* for Kontakt 6.7 (NI PDF
  `KSP_Reference_Manual_6.7_English_15_02_22.pdf`, same folder on NI's site). Used **only**
  for `find_group()`, which K8 no longer documents.
- NI also hosts an online edition (`docs.native-instruments.com/ni-tech-manuals/ksp-manual/`)
  that mentions Kontakt 8.12. It was not used; facts added after 8.0 are not covered.

**Evidence tags** on every fact:

- **[D]** documented: the manual says it in its text (page cited);
- **[E]** inferred from the manual's own example scripts (the manual uses it but never states
  the rule);
- **[I]** inferred: not stated anywhere; our reading;
- **Beast decision:** the manual is silent and T5 needs a rule, so Beast Studio chooses one.
  These are ours, not Kontakt's, and are kept in labelled blocks so they can change without
  touching the facts. None claims Kontakt parity.

**Scope.** Part 1 is the language. Part 2 is the callbacks. Part 3 is the M3b subset, with each
name in `docs/milestones/M3b.md` checked against [K8]. Part 4 is the `ui_*` controls and their
mapping onto the M3b controls model. Part 5 is `set_engine_par`. Part 6 is everything
unsupported. The per-name tracker is [`docs/parity/ksp.md`](../parity/ksp.md); the fixtures
are in [`crates/ph-script/tests/fixtures/ksp/`](../../crates/ph-script/tests/fixtures/ksp/).
Part 8 records how M3b/T5 filled the remaining silences.

---

## Part 0. Corrections to the M3b subset

Every name in M3b.md "KSP: the named subset" was looked up in [K8].

| M3b.md name | In [K8]? | Correction |
|---|---|---|
| `on init`, `on note`, `on release`, `on controller`, `on ui_control`, `on persistence_changed` | yes (ch. 3, pp. 6–18) | none |
| variables `$ % ~ @ !` and `const` | yes (ch. 4, pp. 23–31) | none. **Two kinds the list omits:** `?` (real array, p. 27) and `polyphonic $` (p. 32). `~` reals are of little use without `?` arrays, and `polyphonic` is the documented way to keep per-note state across `wait()`. Proposed for the subset (orchestrator to decide). `const` exists for integers (`const $`, p. 30) and reals (`const ~`, p. 31) only. |
| `if`, `select`, `while` | yes (ch. 6, pp. 51–53) | none. `continue` (p. 50) also exists, inside `while` only; proposed. |
| functions and `call` | yes (ch. 7, p. 54) | none. Functions take no arguments and return nothing [D]. |
| integer and real maths | yes (ch. 5, pp. 38–48) | none |
| `wait` | yes (`wait()`, ch. 18, p. 216) | none. Its unit is **microseconds** [D]. `wait_ticks()` (p. 218) is the tick-based sibling; proposed. |
| `play_note`, `ignore_event`, `note_off` | yes (pp. 81, 126, 79) | none |
| `change_tune`, `change_vol`, `change_pan`, `change_velo`, `change_note` | yes (pp. 111–115) | none |
| `set_event_par`, `get_event_par`, `by_marks` | yes (pp. 129, 122, 110) | none. `by_marks()` is useless without **`set_event_mark()`** (p. 128) and, for removal, `delete_event_mark()` (p. 116); both proposed. Note there is a second, unrelated `by_marks()` for MIDI objects (ch. 16, p. 170): unsupported. |
| `allow_group`, `disallow_group` | yes (pp. 134–135) | none |
| **`find_group`** | **no** | **Renamed.** [K8] documents `get_group_idx(<name>)` (p. 136), which returns `$NI_NOT_FOUND` when no group has that name. The K8 version history (Kontakt 7.1, p. 368) says `get_group_idx()` deprecates `find_group()`. [K6.7] (p. 103) documents `find_group(<name>)` returning **0** when not found (the same as the first group's index). The subset should name `get_group_idx`; `find_group` is kept as a deprecated alias (§3.6). |
| `ui_knob`, `ui_slider`, `ui_menu`, `ui_button`, `ui_switch`, `ui_label` | yes (ch. 8, pp. 56–66) | none. `ui_menu` cannot be filled without **`add_menu_item()`** (p. 219, `on init` only); proposed. |
| `make_persistent`, `set_control_par` | yes (pp. 34, 243) | none. `set_control_par()` takes a UI ID, obtainable only from **`get_ui_id()`** (p. 234); proposed. Its string flavour `set_control_par_str()` and the readers `get_control_par()`/`get_control_par_str()` (p. 227) are the other half; proposed. `read_persistent_var()` (p. 35) is proposed too. |
| `set_engine_par` | yes (p. 107) | none. The constants are `$ENGINE_PAR_VOLUME`, `$ENGINE_PAR_PAN`, `$ENGINE_PAR_TUNE` (p. 305), `$ENGINE_PAR_CUTOFF`, `$ENGINE_PAR_RESONANCE` (p. 309), `$ENGINE_PAR_ATTACK`, `$ENGINE_PAR_RELEASE` (AHDSR, p. 332). **Envelope attack and release cannot be addressed without `get_mod_idx()`** (p. 96): the envelope is named by its modulator slot. Cutoff and resonance need the effect **slot** index of the filter. `get_mod_idx()` is proposed. |
| unsupported: multi scripts | yes (ch. 25, p. 345) | none |
| unsupported: `on pgs_changed` | yes (p. 14) | none |
| unsupported: **NKS** | **no** | [K8] has no NKS feature or command. The nearest things are Komplete UI (`load_komplete_ui()`, `expose_controls`, pp. 224, 237). Nothing named "NKS" can appear in a script, so there is nothing to log by that name. |
| unsupported: `ui_table`, `ui_xy`, `ui_waveform` | yes (pp. 67, 73, 71) | none; the "family" also has `ui_wavetable`, `ui_value_edit`, `ui_text_edit`, `ui_level_meter`, `ui_file_selector`, `ui_mouse_area`, `ui_panel` (ch. 8). |
| unsupported: `load_array`, `save_array` | yes (ch. 15, pp. 158, 164) | none; also `load_array_str`, `save_array_str`, `get_folder`, `load_ir_sample`, `save_midi_file`. |

**Small built-ins the subset implies.** A real script cannot run without some of these, so they
are listed as "proposed" in the parity table for the orchestrator to accept or reject:
`message()` (the log, p. 78), `exit` (p. 76), `inc()`/`dec()` (p. 39), `random()` (p. 44),
`real()`/`int()` (pp. 45–46), the rounding, real-maths and bitwise commands (ch. 5),
`in_range()` (p. 49), `num_elements()` (p. 91), `search()` (p. 92), `event_status()` (p. 117),
`set_text()` (p. 254), `set_knob_label()`/`set_knob_unit()`/`set_knob_defval()` (pp. 245–247),
`fade_in()`/`fade_out()` (pp. 118–119), and the built-in variables of §2.4.

Only some proposals have semantics in this document (the parity table says which). A proposal
the orchestrator accepts that has none yet needs its section written by a spec role before T5
implements it.

---

## Part 1. The language

### 1.1 Source text

- A script is a sequence of **callbacks** (`on <name>` … `end on`) and **function
  definitions** (`function <name>` … `end function`) at top level [D ch. 3 p. 3, ch. 7 p. 54].
  Nothing else may appear at top level [I].
- **One statement per line** [E: every example]. A line ending in `...` continues on the next
  line [E: p. 25 array initializer, p. 100]. 
- **Comments** are enclosed in braces `{ … }` [E: pp. 7, 21, 25, 354]. The manual never states
  whether they may span lines or nest.
- **Identifiers:** a user variable's name, after its type prefix, contains only `0-9`, `a-z`,
  `A-Z` and `_` [D p. 23]. Names beginning with `$NI_`, `$CONTROL_PAR_`, `$EVENT_PAR_`,
  `$ENGINE_PAR_`, `$ZONE_PAR_` or `$LOOP_PAR_` are reserved for built-ins [D p. 23].
- **Case:** not stated. One [K8] example declares `$Time` and later writes `$time` (p. 7),
  which is weak evidence that names are not case-sensitive [E, weak].
- **Integer literals:** decimal digits; hexadecimal as a leading `0`, hex digits, and a
  trailing `h` or `H` (for example `0ff0000h`) [D p. 299; also p. 52 in a `case` range].
  The leading `0` marks the token as a number [D p. 299].
- **Real literals** must contain a decimal point (`2.0`, not `2`); the digits after the point
  may be left out (`2.` means `2.0`); scientific notation with `e` or `E` is allowed
  (`1.25e5`, `2.76e-3`) [D p. 26].
- **String literals** are in double quotes [E: pp. 28, 62, 78]. Escape sequences are not
  documented.

> **Beast decision (lexical).**
> - Comments may span lines and do not nest. An unclosed `{` is a compile error at its line.
> - Identifiers (user variables, built-ins, keywords, function names) match
>   **case-insensitively**; when a use differs in case from its declaration, the compiler logs
>   a warning with the line and continues.
> - `...` must be the last non-blank token on a line; the next line is joined to it.
> - Strings have no escapes; a string ends at the next `"` on the same logical line.
> - A decimal integer literal outside −2147483648…2147483647 is a compile error. A hex
>   literal is read as 32 bits, so `080000000H` is −2147483648 (this is what makes the
>   manual's "catch-all" `case` range on p. 52 cover every value).

### 1.2 Variables and declarations

All user variables are declared with `declare` **inside `on init`** [D p. 23]. Kinds:

| Prefix / form | Kind | Width and range | Source |
|---|---|---|---|
| `declare $x` | integer | 32-bit signed, −2147483648 … 2147483647 | [D p. 24] |
| `declare %a[N]` | integer array | elements as `$`; N ≤ 1000000 | [D p. 25] |
| `declare ~r` | real | 64-bit IEEE double | [D p. 26] |
| `declare ?a[N]` | real array | elements as `~`; N ≤ 1000000 | [D p. 27] |
| `declare @s` | string | up to 320 characters | [D p. 28] |
| `declare !a[N]` | string array | each element up to 320 characters; N ≤ 1000000 | [D p. 29] |
| `declare const $C := v` | integer constant | read-only | [D p. 30] |
| `declare const ~C := v` | real constant | read-only | [D p. 31] |
| `declare polyphonic $p` | integer, one value per note event | 32-bit | [D p. 32] |
| `declare ui_<kind> $w …` | UI widget variable | see Part 4 | [D ch. 8] |

Rules:

- `$` and `~` may be initialized on the declaration line with `:=` [D pp. 24, 26]. **Strings
  (`@`, `!`) cannot** be initialized on the declaration line [D pp. 28, 29].
- An array's size must be a **constant** expression; a variable is not allowed [D pp. 25, 27].
  Products of constants are allowed (`[10 * 8]`, `[$NUM * 4]` with `$NUM` a `const`)
  [E pp. 25, 30].
- An array may be initialized with a parenthesised list. If the list is shorter than the
  array, the **last value fills the rest**; a one-value list fills the whole array
  [D pp. 25, 27].
- Uninitialized variables start at 0 / 0.0 / "" [I; the p. 35 example relies on an
  unpersisted integer reading 0].
- Arrays are indexed from 0 [E: p. 29 indexes 0…11; p. 134 "zero-based" for groups].
- `polyphonic` variables hold a separate value **per note event**, keep that value in the
  matching `on release`, and may only be used in `on note` and `on release` [D p. 32]. All other
  variables are shared by every callback, including callbacks running in parallel while one is
  in `wait()` [D p. 32].
- Constant values cannot be changed [D p. 30].
- `int(~x)` truncates toward zero (2.2 and 2.8 both give 2); a real outside the 32-bit range
  "overflows" and is not converted correctly [D p. 46]. `real($x)` converts an integer to a
  real [D p. 45].

> **Beast decision (variables).**
> - **Integer arithmetic wraps** (two's complement, 32 bits). The manual does not say what
>   happens on overflow.
> - `int()` of a real outside the 32-bit range, or of NaN, gives the value wrapped from the
>   truncated integer modulo 2³², and logs a warning with the line.
> - **Array index out of range:** a read gives 0 / 0.0 / ""; a write does nothing; both log a
>   runtime error with the line, once per line per callback run. (Not stated in [K8].)
> - A string assignment longer than 320 characters is truncated to 320 and logged.
> - **No implicit int/real mixing.** An expression combining an integer and a real operand is a
>   compile error; scripts must use `real()`/`int()` [I: the manual requires reals to be
>   written with a decimal point and offers explicit conversions].
> - `polyphonic` storage is per event ID; reading it outside `on note`/`on release` is a
>   compile error.
> - Declaring a variable outside `on init` is a compile error.

### 1.3 Operators

[D ch. 5, ch. 6]:

| Operator | Operands | Meaning |
|---|---|---|
| `:=` | any | assignment (a statement, not an expression) [D p. 38] |
| `+ - * /`, unary `-` | int or real | arithmetic [D p. 38] |
| `mod` | int | remainder after integer division; `13 mod 8` is 5 [D p. 39] |
| `mod` | real | remainder after division; `4.5 mod 2.0` is 0.5 [D p. 40] |
| `.and. .or. .xor.`, `.not.` | int | bitwise AND, OR, XOR, NOT [D p. 43] |
| `>  <  >=  <=  =  #` | int or real | comparisons; `#` is "not equal" [D p. 49] |
| `and or xor`, `not` | boolean | logic [D p. 49] |
| `&` | string with string, int or real | concatenation; numbers are turned into text [E: pp. 6, 28, 78] |

- `x / y` on integers: the manual only says "division" [D p. 38]. Its examples assume a whole
  result (`$count / 12` used as an octave number, p. 29) [E].
- Boolean operators produce truth values used by `if` and `while` [D p. 49].
- **Precedence is not stated anywhere in [K8].** Constraints the examples impose [E]:
  `$EVENT_NOTE mod 12 = 0` (p. 110) needs `mod` tighter than `=`; `"Entry #" & $count + 1`
  (p. 62) reads naturally only if `+` is tighter than `&`; `$a < 13 and $NOTE_HELD = 1`
  (p. 32) needs comparisons tighter than `and`; `$MARK_1 + $MARK_2` and
  `$HIDE_PART_BG .or. $HIDE_PART_VALUE` combine flags (pp. 128, 11).

> **Beast decision (expressions).**
> - Precedence, tightest first: (1) unary `-`, `.not.`; (2) `*`, `/`, `mod`; (3) `+`, `-`;
>   (4) `.and.`; (5) `.xor.`; (6) `.or.`; (7) `&`; (8) `= # < > <= >=`; (9) `not`;
>   (10) `and`; (11) `xor`; (12) `or`. All binary operators are left-associative.
>   Parentheses override.
> - Integer `/` truncates toward zero; integer `mod` takes the sign of the left operand
>   (so `a = (a / b) * b + (a mod b)`).
> - **Division or `mod` by integer zero** gives 0 and logs a runtime error with the line.
>   Real division by 0.0 follows IEEE (±inf or NaN).
> - Booleans are not values: they may appear only as the condition of `if`, `while` or a
>   boolean operator. Assigning a comparison to a variable is a compile error.
> - `&` converts integers to decimal text and reals to text with up to 6 digits after the
>   point, trailing zeros removed, at least one digit after the point (e.g. `0.5`, `2.0`).
>   [I: [K8] shows reals in `message()` but not their format.]

### 1.4 Built-in arithmetic commands

All [D ch. 5]:

- **Any number:** `abs(x)`; `signbit(x)` (1 if negative, else 0); `sgn(x)` (−1, 0 or 1)
  [p. 38].
- **Integers only:** `inc(x)`, `dec(x)` (statements that add or subtract 1) [p. 39];
  `sh_left(x, n)`, `sh_right(x, n)` (shift by n bits) [p. 43]; `random(min, max)`, an integer
  between min and max **inclusive** [p. 44]; `msb(x)`, `lsb(x)`, the most and least significant
  "byte portion" of a 14-bit value [pp. 47–48] (read as the upper and lower 7-bit halves,
  0…127 each [I]).
- **Reals only:** `exp`, `exp2`, `log` (base e), `log2`, `log10`, `pow(x, y)`, `sqrt`, `cbrt`
  [p. 40]; `ceil`, `floor`, `round` (the result is still a real: `ceil(2.3)` is `3.0`)
  [p. 41]; `cos`, `sin`, `tan`, `acos`, `asin`, `atan` [p. 42].
- **Conversions:** `real(int)`, `int(real)` [pp. 45–46].
- **Range test:** `in_range(x, lo, hi)` is true when lo ≤ x ≤ hi [D p. 49].
- **Constants:** `~NI_MATH_PI`, `~NI_MATH_E` [D p. 286].

> **Beast decision (arithmetic).** `sh_right` is an arithmetic shift (the sign is kept);
> shift counts are taken modulo 32. `round` rounds halves away from zero. Angles are in
> radians [I]. `random()` draws from the render's seeded generator (contract 1), so a render
> repeats exactly; if min > max the two are swapped.

### 1.5 Control statements

[D ch. 6]:

- `if (<cond>)` … [`else` …] `end if`. The `else` part is optional [p. 51]. There is no
  `else if`; nest instead [E p. 51].
- `select (<int expr>)` then any number of `case <const>` or `case <const> to <const>`
  branches, then `end select`. The **first** matching branch runs; there is no default
  branch [D p. 52]. The manual's way to catch everything else is a range spanning the whole
  32-bit integer range [D p. 52].
- `while (<cond>)` … `end while` [p. 53]. **`continue`** skips the rest of the current pass
  and may appear only inside a `while` [D p. 50]. A `while` that contains neither a counter
  nor a `wait()`/`wait_ticks()` is stopped after 10 million passes [D p. 53].
- There is no `for`, `break` or `return` in [K8] [I: none is documented].

> **Beast decision (loops).** The 10-million-pass rule is replaced by the M3b instruction
> budget (contract 1): a callback that exceeds its budget is stopped at the same point live and
> offline and logged. A `case` label must be a constant expression; overlapping ranges are
> allowed (first match wins).

### 1.6 Functions

[D ch. 7, p. 54]:

- `function <name>` … `end function`; the empty parentheses `()` are optional both when
  declaring and when calling.
- `call <name>` runs it. A function must be declared **before** (above) the code that calls
  it.
- No arguments and no return values; functions communicate through variables.
- `exit` inside a function leaves only the function, not the callback [D p. 76].
- Inside a function `$NI_CALLBACK_TYPE` and `$NI_CALLBACK_ID` describe the callback that
  called it [D pp. 3, 284].

> **Beast decision (functions).** A function calling itself, directly or through others, is
> a compile error (there are no arguments, so recursion cannot terminate by design). A
> function that uses a command only allowed in some callbacks (Part 2.3) is checked against
> each callback that calls it.

### 1.7 `wait()` and time

- `wait(<µs>)` pauses the **current callback** for that many **microseconds**; other
  callbacks keep running in the meantime, and the callback then resumes where it stopped
  [D p. 216].
- `wait_ticks(<ticks>)` pauses by MIDI ticks, **960 per quarter note** [D p. 218].
- `stop_wait(<callback-id>, 0|1)` ends a waiting callback's current wait (0) or that wait and
  every later one (1) [D p. 213] (proposed, not in the subset).
- `%NOTE_DURATION[<note>]` holds, per key, the time in microseconds since that key's note
  started; the manual notes it is mainly useful in `on release` [D p. 283] (proposed).
  Beast reads it in rendered time, at the callback's sample time (Beast decision).
- Durations from the host's tempo: `$DURATION_QUARTER`, `$DURATION_EIGHTH`,
  `$DURATION_SIXTEENTH` and their triplets, `$DURATION_BAR` (0 when the clock is not
  running), in microseconds [D p. 281].
- `$ENGINE_UPTIME` is in **milliseconds**, derived from the sample rate (it stays in sync in an
  offline bounce); `$KSP_TIMER` is in microseconds from the CPU clock and should not be used
  musically [D pp. 281–282].
- `change_note()` and `change_velo()` only act before the first `wait()` in `on note`
  [D pp. 111, 114].

> **Beast decision (time).** Per contract 1, all script time is **sample time**:
> `wait(µs)` resumes after `ceil(µs × sample_rate / 1 000 000)` samples, at least 1 for any
> positive argument; `wait(0)` and negative arguments do not suspend (negative is logged).
> `wait_ticks` converts through the project tempo. `$ENGINE_UPTIME` counts rendered samples
> (milliseconds, truncated). `$KSP_TIMER` also counts rendered time, in microseconds, so
> scripts stay deterministic. Callbacks waiting to resume are woken in order of resume time,
> then in order of when they started waiting.

---

## Part 2. Callbacks

### 2.1 The callbacks

[D ch. 3]. Each is written `on <name>` … `end on` [p. 3]; `exit` ends the callback at once
[p. 76].

| Callback | Runs when | Source |
|---|---|---|
| `on init` | the script has compiled without errors or warnings; also when the instrument or a script preset is loaded and when the engine restarts | [D p. 7] |
| `on persistence_changed` | **after `on init`**, and whenever a snapshot is loaded | [D p. 13] |
| `on note` | a MIDI Note On is received | [D p. 10] |
| `on release` | a MIDI Note Off is received, or `note_off()` releases a note | [D pp. 16, 79] |
| `on controller` | a MIDI CC, Pitch Bend or Channel Pressure message is received | [D p. 6] |
| `on ui_control (<widget>)` | the user changes that widget | [D p. 18] |
| `on ui_controls` | the user changes **any** widget; runs **before** that widget's own `on ui_control` | [D p. 19] |
| `on ui_update` | any GUI change in Kontakt; can run very often | [D p. 22] |
| `on poly_at` | a Polyphonic Aftertouch message is received | [D p. 15] |
| `on rpn` / `on nrpn` | an RPN / NRPN message is received | [D p. 17] |
| `on listener` | at intervals set by `set_listener()`, or on host transport start/stop | [D p. 9] |
| `on note_controller` | a MIDI 2.0 per-note controller from another script slot | [D p. 11] |
| `on async_complete` | an asynchronous command (loading, saving) finishes | [D p. 4] |
| `on pgs_changed` | any script slot runs `pgs_set_key_val()` | [D p. 14] |

M3b supports the first six plus `on ui_controls` as a proposal; the rest are unsupported
(Part 6).

### 2.2 Order and concurrency

- `on init` runs first; `on persistence_changed` always follows it [D p. 13]. Persistent
  values are restored **at the end of `on init`**, so inside `on init` they still hold their
  declared values unless `read_persistent_var()` is called first [D pp. 34–35].
- For one widget change: `on ui_controls`, then `on ui_control (<that widget>)` [D p. 19].
  A button's callback fires on mouse **up**, a switch's on mouse **down** [D pp. 56, 66].
  Setting a widget's value from the script (assignment or `$CONTROL_PAR_VALUE`) does **not**
  run its UI callback [D p. 291].
- A Note Off for a note runs `on release`, which sees the same `$EVENT_ID` and the
  `polyphonic` values of the matching `on note` [D p. 32; I: same ID].
- Callbacks may run **in parallel**: while one is paused in `wait()`, others run, and
  ordinary variables are shared between them [D pp. 32, 216].
- Five script slots process events left to right [D p. 355 "the usual left-to-right
  processing order"; p. 278 `$EVENT_PAR_SOURCE` 0…4]. M3b runs one script per instrument.

> **Beast decision (schedule; provisional, owned by T0 contract 1).** M3b contract 1 fixes one order: events are processed in
> timestamp order; at equal timestamps, Note Offs before Note Ons, controllers before notes,
> then arrival order. Each callback runs until it ends, exits or reaches a `wait()`; then the
> next due callback runs. `on init` and `on persistence_changed` run before any MIDI event.

### 2.3 Where built-ins are allowed

Only facts the manual states; everything else is allowed everywhere unless Part 6 marks it
unsupported.

| Built-in or variable | Allowed in | Source |
|---|---|---|
| `declare …` | `on init` only | [D p. 23] |
| `read_persistent_var()`, `watch_var()`, `watch_array_idx()`, `disable_logging()`, `add_menu_item()`, `expose_controls` | `on init` only | [D pp. 35, 36, 37, 75, 219, 224] |
| `$CONTROL_PAR_ALLOW_AUTOMATION`, `$CONTROL_PAR_AUTOMATION_ID` (set) | `on init` only | [D p. 294] |
| `polyphonic` variables | `on note`, `on release` | [D p. 32] |
| `$EVENT_ID`, `$EVENT_NOTE` | set in `on note`, `on release` | [D p. 277] |
| `$EVENT_VELOCITY` | set in `on note` | [D p. 277] |
| `ignore_event()` | `on note`, `on release` | [D p. 126] |
| `change_note()`, `change_velo()` | `on note` only, before its first `wait()` | [D pp. 111, 114] |
| `allow_group()`, `disallow_group()` | `on note`, `on release` | [D pp. 134, 135] |
| `ignore_controller` | `on controller` (and `on poly_at`) | [D p. 77] |
| `$CC_NUM` | set in `on controller` | [D p. 277] |
| `set_controller()` | **not** in `on init` | [D p. 82] |
| `continue` | inside `while` | [D p. 50] |

> **Beast decision (misuse).** Using a callback-restricted command where it is not allowed
> is a **compile error** when the compiler can see it (directly in a callback body), and a
> logged runtime no-op when it is reached through a function from a callback that may not
> use it. `$EVENT_ID` etc. outside `on note`/`on release` read 0.

### 2.4 Event and MIDI variables (subset)

[D ch. 21, pp. 275–286]:

| Name | Meaning |
|---|---|
| `$EVENT_ID` | unique ID of the note event that started `on note` / `on release` |
| `$EVENT_NOTE` | its note number |
| `$EVENT_VELOCITY` | its velocity (`on note`) |
| `$ALL_EVENTS` | stands for every event wherever an event ID is taken |
| `$MARK_1` … `$MARK_28` | event marks, combinable into a bitmask |
| `$ALL_GROUPS` | every group, for `allow_group()`/`disallow_group()` |
| `$NUM_GROUPS` | number of groups in the instrument |
| `%CC[n]` | current value of controller n |
| `$CC_NUM` | the controller that started `on controller` |
| `%CC_TOUCHED[n]` | 1 if controller n changed |
| `$VCC_PITCH_BEND`, `$VCC_MONO_AT` | the pseudo-controller numbers for pitch bend and channel pressure (in `%CC[]`, `$CC_NUM`) |
| `$NOTE_HELD` | 1 while the key that started the callback is held |
| `%KEY_DOWN[n]` | 1 while key n is held |
| `%NOTE_DURATION[n]` | µs since key n started (mainly useful in `on release`) |
| `$DURATION_QUARTER` etc. | see §1.7 |
| `$ENGINE_UPTIME`, `$KSP_TIMER` | see §1.7 |
| `$NI_CALLBACK_TYPE`, `$NI_CALLBACK_ID`, `$NI_CB_TYPE_*` | which callback is running [p. 284] |
| `$NI_UI_ID` | UI ID of the widget that started `on ui_control(s)` [p. 284] |
| `$NI_NOT_FOUND` | returned by `get_group_idx()`, `get_mod_idx()` when nothing matches [pp. 96, 136] |

Value ranges stated by [K8]: CC and channel pressure 0…127, pitch bend −8192…8191
(`set_controller`, p. 82); the `select` example on p. 52 tests −8191…8191 [E]. Constant values
of `$ALL_EVENTS`, `$MARK_n`, `$VCC_*`, `$NI_NOT_FOUND` and the `$NI_CB_TYPE_*` set are **not
stated** [I].

> **Beast decision (constant values).** `$MARK_n` is `2^(n−1)` (the manual calls them a
> bitmask and sums them). `$VCC_PITCH_BEND` = 128, `$VCC_MONO_AT` = 129, so `%CC[]` has 130
> cells. `$ALL_EVENTS`, `$ALL_GROUPS` and `$NI_NOT_FOUND` are distinct negative values chosen by
> T5 (`$NI_NOT_FOUND` = −1). Scripts that depend on the numeric value of a built-in constant are
> not supported.

---

## Part 3. The M3b subset: exact semantics

Event IDs below may be one ID, `$ALL_EVENTS`, or `by_marks(...)` unless stated [D p. 110].

### 3.1 `play_note(note, velocity, offset, duration)` → event ID

[D p. 81] Creates a new note event: a Note On now and a Note Off later.
- `note` 0…127; `velocity` 1…127 [D].
- `offset`: sample start offset in **µs** [D].
- `duration` in **µs**; **−1** means the new note ends when the note that started the
  callback is released; **0** means the whole sample plays (a looped sample would play
  forever) [D].
- Returns the new event's ID [D].
- A new note runs `on note`? Not stated for the same slot [I].

> **Beast decision.** Out-of-range note or velocity: clamp, and log once. A note generated
> by `play_note()` does **not** run this script's own `on note` or `on release` (no feedback
> loops; [K8] does not say what happens within one slot). `note_off()` on such a note
> releases its voice directly. `duration = −1` outside
> `on note`/`on release` behaves like 0. `offset` is converted to samples like `wait`.
> Duration 0 on a looped zone: the note lasts until `note_off()` or the end of the render.

### 3.2 `ignore_event(id)`

[D p. 126] In `on note` or `on release`, drops the event: in `on note` no voice starts; in
`on release` the voice does not get its Note Off [I for the release half]. Its volume, tune
and pan are lost but can still be read with `get_event_par()` [D].

### 3.3 `note_off(id [, offset])`

[D p. 79] Releases a note as if its key had been let go: it runs `on release` and moves the
voice into the release part of its volume envelope. (For notes this script generated, see
the Beast decision in §3.1.) The optional `offset` (µs, since K8)
delays it and overrides a `play_note()` duration [D].

### 3.4 Event changes

| Command | Unit and range | `mode` (relative bit) | Restrictions | Source |
|---|---|---|---|---|
| `change_tune(id, amount, mode)` | millicents; 100000 = one semitone | 0 absolute (replaces earlier tune), 1 relative (adds) | event level only; not the instrument tune, not modulation | [D p. 113] |
| `change_vol(id, amount, mode)` | millidecibels; 1000 = 1 dB | 0 absolute, **overriding** zone volume; 1 relative; 2 absolute but zone volume kept | event level only | [D p. 115] |
| `change_pan(id, amount, mode)` | −1000 (left) … 1000 (right) | 0, 1, 2 as above, for pan | event level only | [D p. 112] |
| `change_velo(id, velocity)` | velocity | — | `on note`, before the first `wait()`; one ID only (no `$ALL_EVENTS`); becomes `$EVENT_VELOCITY` | [D p. 114] |
| `change_note(id, note)` | note number | — | `on note`, before the first `wait()`; one ID only; becomes `$EVENT_NOTE` | [D p. 111] |

- If the voice is already running, `change_note`/`change_velo` change only the variable
  [D pp. 111, 114].
- Mode 2 exists since Kontakt 7.1 [D p. 368]. The p. 112 text for `change_pan` mode 2 speaks of
  "zone volume" where pan is meant (the 7.1 history says "pan/volume") [D p. 368; I].

> **Beast decision (event model).** Each event carries `tune` (millicents), `vol`
> (millidecibels) and `pan` (−1000…1000), all starting at 0, and two flags, `vol_zone` and
> `pan_zone`, starting **true** (the zone's own volume/pan applies).
> - mode 0: `value := amount`, and the flag becomes **false** (zone value ignored);
> - mode 1: `value := value + amount`; the flag is unchanged;
> - mode 2: `value := amount`, and the flag becomes **true**.
> - `change_tune` has modes 0 and 1 only and no flag (the zone's tuning always applies).
>
> The voice plays at zone value (if the flag is true) + event value. `pan` is clamped to
> ±1000 after each change. A change to a sounding voice takes effect at the change's sample
> time. Fixture 09 walks through all three modes.

### 3.5 Event parameters and marks

- `set_event_par(id, par, value)` / `get_event_par(id, par)` [D pp. 122, 129].
  Parameters: `$EVENT_PAR_0` … `$EVENT_PAR_3` (free for the script); `$EVENT_PAR_VOLUME`,
  `$EVENT_PAR_PAN`, `$EVENT_PAR_TUNE`, `$EVENT_PAR_NOTE`, `$EVENT_PAR_VELOCITY`,
  `$EVENT_PAR_REL_VELOCITY`, `$EVENT_PAR_MIDI_CHANNEL`. Read-only: `$EVENT_PAR_SOURCE` (−1
  from outside, else the creating slot 0…4), `$EVENT_PAR_PLAY_POS` (µs in the zone),
  `$EVENT_PAR_ZONE_ID` (only after the voice has started, e.g. after `wait(1)`; −1 if none)
  [D pp. 122, 278]. Setting `$EVENT_PAR_NOTE` is the same as `change_note` [D p. 129].
- Units of `$EVENT_PAR_VOLUME`/`PAN`/`TUNE`: not stated; the p. 126 example passes them to
  `change_vol`/`change_pan`/`change_tune` in relative mode, so they share those commands'
  units [E].
- `%EVENT_PAR[n]` holds `$EVENT_PAR_0…3` (and custom 4–15) for `$EVENT_ID` [D p. 278].
- `set_event_mark(id, mark)` adds marks; several at once by `.or.` or `+` [D p. 128].
  `delete_event_mark(id, mark)` removes them [D p. 116]. `by_marks(mask)` stands for every
  event carrying any of the marks in the mask, wherever an ID is taken [D p. 110].

> **Beast decision (event lifetime).** An event's parameters stay readable from its
> creation until its Note Off has been processed **and** every callback started for it has
> ended, whether or not it was ignored (the p. 126 example reads an ignored event after a
> `wait()` [E]). After that, or for an ID that never existed, `get_event_par` returns 0 and
> logs.
> `$EVENT_PAR_PLAY_POS` and `$EVENT_PAR_ZONE_ID` are supported read-only. `by_marks()` with a
> command that needs one ID (`change_note`, `change_velo`) is a runtime error, logged.

### 3.6 Groups

- `allow_group(i)` / `disallow_group(i)`: make group i (zero-based) available / unavailable
  for the event being processed; `$ALL_GROUPS` addresses all. Only in `on note`/`on release`;
  only effective before the voice starts [D pp. 134–135].
- `get_group_idx(name)`: the index of the group with that name, or `$NI_NOT_FOUND`
  [D p. 136, since 7.1 p. 368].
- `find_group(name)`: deprecated in 7.1 [D p. 368]; returns the index, or **0** if not found
  [D K6.7 p. 103].
- `$NUM_GROUPS`, `group_name(i)` [D pp. 275, 138] (proposed).

> **Beast decision.** All groups start allowed for each event. Group names match exactly
> (case-sensitive) against the Beast instrument's group names. `find_group` is accepted,
> behaves as in [K6.7], and logs a deprecation note once.

### 3.7 Messages and exit

`message(text)` shows text in Kontakt's status line [D p. 78]; in Beast Studio it writes to the
script log (`sampler.script_log`). `exit` ends the callback or the current function
[D p. 76].

---

## Part 4. UI controls in the subset

### 4.1 Declarations

| Declaration | Value | Notes | Source |
|---|---|---|---|
| `declare ui_knob $k (min, max, ratio)` | integer min…max | display value = value ÷ `ratio`; automatable | [D p. 61; p. 294] |
| `declare ui_slider $s (min, max)` | integer min…max | automatable; default via `$CONTROL_PAR_DEFAULT_VALUE` | [D p. 65; p. 245] |
| `declare ui_button $b` | 0 / 1 | callback on mouse up; **cannot** be MIDI-learned or automated | [D p. 56] |
| `declare ui_switch $s` | 0 / 1 | callback on mouse down; can be MIDI-learned and automated | [D p. 66] |
| `declare ui_menu $m` | the selected entry's **value** | entries by `add_menu_item($m, text, value)` in `on init` only | [D pp. 62, 219]; value = entry value [E p. 135] |
| `declare ui_label $l (w, h)` | — (text only) | w 1…6, h 1…16 grid units | [D p. 59] |

- A widget's variable reads and writes its value like an ordinary `$` variable [E pp. 56, 61].
- `get_control_par(id, $CONTROL_PAR_VALUE)` on a menu returns the **selected index**, not the
  entry's value [D p. 219].
- The meaning of a negative knob `ratio` is not stated (one example uses −10, p. 61) [I].
- `set_knob_defval($k, v)` sets the knob's default (the value it returns to on Ctrl/Cmd-click)
  [D p. 245]. `set_knob_label($k, text)` and `set_knob_unit($k, unit)` set its shown text and
  unit mark (`$KNOB_UNIT_NONE`, `_DB`, `_HZ`, `_PERCENT`, `_MS`, `_ST`, `_OCT`) [D pp. 246–247,
  284]. `set_text($w, text)` sets a label's text or a widget's display name [D p. 254].

### 4.2 Persistence

- `make_persistent(var)`: the value is saved with the instrument and with snapshots, and
  restored at the **end** of `on init` [D p. 34]. When the script is replaced, persistent
  values whose variable **names** match are kept [D p. 34].
- `read_persistent_var(var)`: in `on init`, loads the saved value immediately [D p. 35].
- `make_instr_persistent(var)`: saved with the instrument only, not snapshots [D p. 33]
  (proposed).

> **Beast decision (provisional, owned by T0 contract 4).** Persistent values are stored in the native instrument under
> `scripts/` state, keyed by variable name, and restored in this order: run `on init` →
> restore → run `on persistence_changed`. A value outside a widget's declared range is
> clamped on restore.

### 4.3 `set_control_par` and the M3b controls model

`set_control_par(ui_id, par, value)`, `set_control_par_str(ui_id, par, text)`,
`get_control_par(ui_id, par)`, `get_control_par_str(ui_id, par)` [D pp. 227, 243]. `ui_id`
comes from `get_ui_id(var)`; IDs are handed out in declaration order starting at **32768**,
and ordinary variables get one too (unusable with these commands) [D p. 234]. Setting
`$CONTROL_PAR_VALUE` does not run the widget's callback [D p. 291].

How each control parameter maps onto the M3b controls model (contract 2: id, kind, range,
default, display unit/steps/labels, bindings):

| Control parameter | Get/set | Maps to | Source |
|---|---|---|---|
| `$CONTROL_PAR_VALUE` | both | the control's value | [D p. 291] |
| `$CONTROL_PAR_DEFAULT_VALUE` | both (knob, slider) | default | [D p. 291] |
| `$CONTROL_PAR_MIN_VALUE`, `$CONTROL_PAR_MAX_VALUE` | get only | range | [D p. 291] |
| `$CONTROL_PAR_LABEL` (str) | both | display label (also the automation value text) | [D p. 292] |
| `$CONTROL_PAR_TEXT` (str) | both | the control's display name | [D p. 292] |
| `$CONTROL_PAR_UNIT` | both | display unit (`$KNOB_UNIT_*`) | [D p. 292] |
| `$CONTROL_PAR_HELP` (str) | both | tooltip / description | [D p. 292] |
| `$CONTROL_PAR_SHORT_NAME` (str) | both | short name | [D p. 292] |
| `$CONTROL_PAR_AUTOMATION_NAME` (str) | both | automation-lane name | [D p. 294] |
| `$CONTROL_PAR_ALLOW_AUTOMATION` | both, set in `on init` only | whether the control is an automation target | [D p. 294] |
| `$CONTROL_PAR_AUTOMATION_ID` | both, set in `on init` only, 0…2047 | stable automation id | [D p. 294] |
| `$CONTROL_PAR_CUSTOM_ID` | both | stored, script-only tag | [D p. 287] |
| `$CONTROL_PAR_TYPE` | get only | kind (`$NI_CONTROL_TYPE_KNOB`, …) | [D p. 287] |
| `$CONTROL_PAR_HIDE` | both | visibility in the generic panel / skin | [D p. 288] |
| `$CONTROL_PAR_POS_X/_Y`, `_WIDTH`, `_HEIGHT`, `_GRID_*` | both | skin layout hints (T6), else ignored | [D p. 288] |
| `$CONTROL_PAR_NUM_ITEMS`, `$CONTROL_PAR_SELECTED_ITEM_IDX` | get only (menu) | menu labels / selected step | [D p. 298] |

All other control parameters (pictures, fonts, colours, mouse behaviour, Z layer, key
modifiers, the per-widget ones of ch. 22 for unsupported widgets) are **logged and ignored**.

> **Beast decision (kinds; provisional, owned by T0 contract 2).** knob → continuous control with integer steps over
> `min…max`, display divided by `ratio`; slider → same, no ratio; switch → toggle,
> automatable; button → momentary-style toggle, **not** automatable (as in [K8]); menu →
> stepped control whose steps are the entries in declaration order, value = the entry's
> value; label → a read-only text control. The control id is the KSP variable name without
> its prefix (that is also what `$CONTROL_PAR_IDENTIFIER` returns [D p. 292]).

---

## Part 5. `set_engine_par` in the subset

`set_engine_par(par, value, group, slot, generic)`; `get_engine_par(par, group, slot,
generic)` [D pp. 99, 107]:

- `value`: **0 … 1000000** for continuous parameters; 0 / 1 for switches; stepped
  parameters use listed constants or a stated integer span [D p. 107].
- `group`: zero-based group index, or **−1** for the instrument level (buses and main effects
  are instrument level too) [D p. 107].
- `slot`: the effect slot (zero-based) for group/instrument effects; the index from
  `get_mod_idx()` for modulators and modulation intensities; otherwise −1 [D p. 107].
- `generic`: send/insert/main bus or bus number for instrument effects
  (`$NI_SEND_BUS`, `$NI_INSERT_BUS`, `$NI_MAIN_BUS`, `$NI_BUS_OFFSET + 0…15`), the modulation
  target from `get_target_idx()` for internal modulators; otherwise −1 [D p. 107].
- `get_mod_idx(group, name)` returns the slot of the modulator with that name, or
  `$NI_NOT_FOUND` [D pp. 96, 368]. Names come from the instrument (Kontakt lets developers
  rename them) [D p. 96].
- Some engine parameters apply asynchronously, especially effect type changes [D p. 107].
- `get_engine_par_disp()` returns the value as display text [D p. 101] (unsupported in M3b).

The subset's parameters:

| KSP constant | Where | Address | [K8] says | Fact tag |
|---|---|---|---|---|
| `$ENGINE_PAR_VOLUME` | instrument, group or bus volume | `group`, `-1`, `-1` (bus: `generic`) | 0…1000000 | range [D p. 305/107]; curve not stated |
| `$ENGINE_PAR_PAN` | instrument, group or bus pan | as volume | 0…1000000 | range [D]; curve not stated |
| `$ENGINE_PAR_TUNE` | instrument or group tune | `group`, `-1`, `-1` | 0…1000000 | range [D]; curve not stated |
| `$ENGINE_PAR_CUTOFF` | cutoff of any filter | `group`, effect `slot`, `-1` | 0…1000000 | range [D p. 309]; curve not stated |
| `$ENGINE_PAR_RESONANCE` | resonance of any filter | as cutoff | 0…1000000 | range [D]; curve not stated |
| `$ENGINE_PAR_ATTACK` | AHDSR attack | `group`, `get_mod_idx()` slot, `-1` | 0…1000000 | range [D p. 332]; curve not stated; `$ENGINE_PAR_ATTACK_UNIT` selects tempo sync [D p. 332] |
| `$ENGINE_PAR_RELEASE` | AHDSR release | as attack | 0…1000000 | as attack |

**The manual states no mapping from 0…1000000 to dB, pan position, semitones, Hz or
seconds** for any of these. Facts it does state nearby: the bipolar modulation intensity
treats **500000 as "no modulation"** [D p. 332], and the Flex Envelope stage time is
**1000000 = one second** [D p. 333]; neither is in the subset. A [K8] example gives a volume
knob a default of 630000 next to a dB unit (p. 22) without saying what level that is [E].

> **Beast decision (engine-parameter curves).** Provisional and **Beast-chosen**: these
> numbers were picked to fit Beast Sampler's own parameter ranges, not from any belief about
> Kontakt's curves, and make no parity claim. They may be refined only from observation
> through the owner's private importer, never from other sources. (The one input from [K8]
> is the 630000 default in an example.)
> - **volume:** two straight lines in dB, meeting at 630000 = 0 dB (so the value the manual's
>   example uses as a default is unity gain): for `v ≥ 630000`, dB = `12 × (v − 630000) /
>   370000` (up to +12 dB at 1000000); for `0 < v < 630000`, dB = `60 × (v − 630000) /
>   630000` (down to −60 dB); `v = 0` is silence (Beast-chosen).
> - **pan:** `(v − 500000) / 500000` → −1 (left) … +1 (right), centre at 500000 (Beast-chosen).
> - **tune:** `(v − 500000) / 500000 × 36` semitones, centre 500000 = 0 (Beast-chosen).
> - **cutoff:** exponential, 20 Hz at 0 to 20 kHz at 1000000 (Beast-chosen).
> - **resonance:** linear 0…1 of the Beast filter's resonance range (Beast-chosen).
> - **attack / release:** time in ms = `25000 ^ (v / 1000000) − 1`, i.e. 0 ms at 0 and about
>   25 s at 1000000 (Beast-chosen); the `_UNIT` parameters are logged (tempo sync unsupported).
> - `slot`/`generic` must address an existing Beast filter or the group's volume envelope;
>   otherwise the call is logged and ignored.
> - **Addressing (open, provisional):** a Beast group's filter slot index is the filter's
>   position (zero-based) in that group's per-group effect list (M3); `get_mod_idx(group,
>   name)` finds a Beast modulator by the name the native instrument gives it, and returns
>   `$NI_NOT_FOUND` otherwise. How the native format names modulators (and whether imported
>   instruments carry Kontakt-style names) is not settled; T0/T5 decide it with
>   `haus-instrument.md`. `get_engine_par` returns the last value set
>   (or the value the curve gives for the current Beast parameter).

---

## Part 6. Unsupported in M3b (always logged by name, with the line)

Every name below compiles, so scripts using them still load.

> **Beast decision (logging).** At load the compiler writes **one report** listing every
> unsupported name with its line (callbacks included). At run time each unsupported command
> logs `unsupported: <name> (line L)` when reached, once per line per callback run, and does
> nothing; one that returns a value returns 0, 0.0 or "". An unsupported callback never runs.
> Unsupported widgets are declared as plain variables of their type, so the rest of the script
> can still read and write them. `docs/parity/ksp.md` lists each name.

**Parse rules that let unsupported code compile** (so T5 can load real scripts):

- **Unsupported widget declarations** take these forms [D ch. 8]: `ui_table %a[N] (w, h,
  range)`; `ui_xy ?a[N]`; `ui_value_edit $v (min, max, ratio)`; `ui_waveform $v (w, h)`;
  `ui_text_edit @v`; `ui_file_selector $v`, `ui_level_meter $v`, `ui_mouse_area $v`,
  `ui_panel $v`, `ui_wavetable $v`.
- **Bare identifiers as arguments** (no type prefix) occur only as PGS key names, which are
  "like a variable name": letters and digits, not starting with a digit, at most 64
  characters [D p. 355], and as preprocessor condition symbols [D p. 353].
- **Preprocessor:** `SET_CONDITION(sym)`, `RESET_CONDITION(sym)`, `USE_CODE_IF(sym)` …
  `END_USE_CODE`, `USE_CODE_IF_NOT(sym)` … `END_USE_CODE`. The manual describes them as acting
  before the script runs: code in a block whose condition fails is never passed on, and the
  two `*_CONDITION` lines are not real commands (they cannot sit inside `if`) [D p. 354].
  Symbols carry over to later script slots [D p. 354].

> **Beast decision (parsing).**
> - A bare identifier is accepted as an argument only to `pgs_*` commands and preprocessor
>   lines; it is kept as text. Anywhere else it is a compile error.
> - The preprocessor runs as a text pass in source order before compiling, with symbols set
>   only by `SET_CONDITION` lines earlier in the same script (one slot, no system scripts).
>   Blocks are kept or dropped as documented; each directive and each `NO_SYS_SCRIPT_*` symbol
>   is logged once as approximated.
> - A call to a name that is in [K8] but not supported compiles as an unsupported call
>   (logged when reached). A name that is in neither [K8] nor `docs/parity/ksp.md` is a compile
>   error ("unknown command"), so typos are not silently logged.

- **Callbacks:** `on ui_update`, `on poly_at`, `on rpn`, `on nrpn`, `on listener`,
  `on note_controller`, `on async_complete`, `on pgs_changed`. (`on ui_controls` is proposed.)
- **Multi scripts** (ch. 25): `on midi_in`, `ignore_midi`, `set_midi()`, the `$MIDI_*`
  variables. A multi script as a whole is refused with one log line.
- **Widgets:** `ui_table`, `ui_xy`, `ui_waveform`, `ui_wavetable`, `ui_value_edit`,
  `ui_text_edit`, `ui_level_meter`, `ui_file_selector`, `ui_mouse_area`, `ui_panel`, and their
  commands (`attach_zone`, `attach_level_meter`, `set_table_steps_shown`, `fs_*`,
  `get/set_ui_wf_property`, …).
- **Files and storage** (ch. 15): `load_array`, `load_array_str`, `save_array`,
  `save_array_str`, `get_folder`, `load_ir_sample`, `save_midi_file`, `load_midi_file`.
- **MIDI objects** (ch. 16): every `mf_*` command and the MIDI-object `by_marks`/`by_track`.
- **MIR** (ch. 17): `detect_*`.
- **PGS** (ch. 26): `pgs_*`.
- **Preprocessor** (ch. 26): `SET_CONDITION`, `RESET_CONDITION`, `USE_CODE_IF`,
  `USE_CODE_IF_NOT`, `END_USE_CODE`, the `NO_SYS_SCRIPT_*` symbols, `reset_rls_trig_counter`,
  `will_never_terminate`.
- **Zones** (ch. 20): `get/set_zone_par`, `get/set_loop_par`, `get/set_sample`, `find_zone`,
  slice functions, user zones.
- **Keyboard colouring** (ch. 14): `set_key_*`, `get_key_*`, `set_keyrange`,
  `remove_keyrange` (a later skin track may adopt them).
- **Engine parameters with no Beast equivalent:** every `$ENGINE_PAR_*` not in Part 5,
  including effect types and subtypes, Source-module modes, Time Machine and Wavetable
  parameters, all insert, send and bus effects, other modulators, and the `_UNIT` sync
  parameters; plus `get_engine_par_disp`, `get_engine_par_disp_ext`, `output_channel_name`,
  `get/set_voice_limit`, `redirect_output`.
- **Other MIDI output:** `set_controller`, `set_rpn`, `set_nrpn`, `set_poly_at`,
  `set_note_controller`, `ignore_controller`.
- **Performance view and Komplete UI:** `make_perfview`, `load_performance_view`,
  `load_komplete_ui`, `expose_controls`, `set_ui_height*`, `set_ui_width_px`, `set_ui_color`,
  `set_skin_offset`, `set_script_title`, `move_control*`, `hide_part`, `get_font_id`,
  `set_control_help`, the picture and font control parameters.
- **Debugging and misc:** `watch_var`, `watch_array_idx`, `disable_logging` (accepted, no
  effect), `set_snapshot_type`, `set_map_editor_event_color`, `dont_use_machine_mode`,
  `purge_group`, `get_purge_state`, `listener` commands (`set_listener`,
  `change_listener_par`), `wait_async`, `ms_to_ticks`/`ticks_to_ms` (proposed later).
- **Deprecated names** [D p. 368]: `find_mod`, `find_target`, `is_zone_empty`, `real_to_int`,
  `int_to_real` are not in [K8]. `real_to_int`/`int_to_real` are accepted as aliases of
  `int()`/`real()` with a deprecation log line [I: the 7.1 note says `int()`/`real()` replace
  them]; the others are unsupported.

**Encrypted or protected scripts** are not KSP text this interpreter can read; M3b reports
them plainly ("this script is protected; it does not run", M3b.md hard boundary).

---

## Part 7. Deliberate deviations from documented behaviour

These Beast decisions do not fill a silence: they **change** something [K8] states. Their
parity rows are marked "approximated" when T5 lands them.

| Documented in [K8] | Beast Studio | Why |
|---|---|---|
| `note_off()` always runs `on release` [p. 79] | not for notes this script generated with `play_note()` (§3.1) | no feedback loops within one script slot |
| a `while` without counter or wait stops after 10 million passes [p. 53] | every callback is stopped by the instruction budget instead (§1.5) | contract 1 determinism |
| `$KSP_TIMER` follows the CPU clock [p. 282] | counts rendered time in µs (§1.7) | determinism; live and offline must match |
| five script slots, processed left to right [pp. 278, 355] | one script per instrument; `$EVENT_PAR_SOURCE` is −1 or 0 | M3b scope |
| `message()` shows the status line [p. 78] | writes to the script log | there is no status line |
| `disable_logging()` hides messages [p. 75] | accepted, no effect: the log is always kept | agents read the log |
| `play_note()`'s `offset` starts the sample later [p. 81] | ignored; notes start at the zone's start; logged once per script (M3b/T5) | the host has no per-note sample offset |
| `note_off()`'s `offset` delays the release | ignored; the note is released at once; logged once (M3b/T5) | the host releases at the callback's time |
| `note_off()` on an incoming note runs `on release` as its own callback | its `on release` runs at once, inside the callback that called `note_off()` and on its budget (M3b/T5) | one host callback per event keeps the schedule fixed |
| a callback stopped by its budget keeps what it did | the host drops its actions; the engine forgets the notes it started and puts back the incoming note and the controls; ordinary variables keep what was written before the stop (M3b/T5) | contract 1: an overrun plays the event unscripted |
| `allow_group()` and `disallow_group()` address every group | the first 64 groups can be chosen; groups from 64 on always play (logged when named) (M3b/T5) | the note-on carries a 64-bit group mask |

---

## Part 8. Implementation notes (M3b/T5)

How the interpreter (`crates/ph-script/src/ksp/`) fills places where Parts 1–6 are silent.
Each is a **Beast decision**; none claims Kontakt parity.

**Pipeline and budget.** The preprocessor runs first (§6), then the lexer, the parser and the
checker; each callback and function compiles to a flat list of instructions (assign, run a
command, declare, jump, jump-if-not, select, call, exit, wait). Expressions stay small typed
trees evaluated whole. **One interrupt point is charged per instruction executed**, so every
statement and every pass of a `while` (its test and its back jump) costs points; filling an
array from an initializer costs one point more per 16 cells. A `wait()` parks the callback
(position, call stack, event) under a timer; its next part starts on a fresh budget.

**Compile-time rules.**
- Names are case-insensitive; a name spelled in another case than its declaration compiles
  with a warning naming both.
- No implicit mixing of integers and reals (`real()`/`int()` convert); `&` makes a string of
  any number or string; `and`/`or`/`xor`/`not` take only conditions, and a condition is not a
  value.
- Functions are declared above the code that calls them; a function calling itself is an
  error. A command that is restricted to some callbacks (§2.3) is a compile error directly in
  another callback, and a logged no-op when reached through a function.
- `2147483648` is accepted only right after a minus sign; `-(-2147483648)` wraps. Integer
  arithmetic wraps at 32 bits; `int()` of a real outside the range wraps and is logged.
- Limits: brackets nest at most 200 deep and one expression has at most 400 operators (the
  checker and the interpreter walk expression trees recursively); arrays hold 1 to 1 000 000
  cells; strings are cut to 320 characters (logged); `call` chains go at most 64 deep.
- A multi script (`on midi_in`) does not compile: it is refused as a whole.

**Run-time errors** are logged with their line and the callback carries on: division by zero
gives 0; an array index outside the array reads 0 and writes nothing; a polyphonic variable
outside a note's callback reads 0.

**Log lines.**
- At load, **one** warning lists every unsupported name with its line, in line order
  (`unsupported, skipped: ui_table (line 15), load_array (line 17), …`), with unsupported
  callbacks as `on <name>` and constants with their prefix.
- When reached: `unsupported: <name> (line L)`, once per line per callback run.
- `message()` writes an info line. Deprecated aliases log once per script.

**Values.** Reals print with up to six decimals, trailing zeros removed, at least one digit
after the point (`4.0`, `0.25`). The values of the built-in constants are Beast's: `$NI_NOT_FOUND`
= −1, `$ALL_EVENTS` = −2, `$ALL_GROUPS` = −3, `$MARK_n` = 2^(n−1) (28 marks), `by_marks(m)` =
`0x80000000 | m`, the event, control and engine parameter constants are small distinct
numbers, and `$NI_CONTROL_TYPE_*` follow the documented `KNOB` = 1 in the order knob, slider,
menu, button, switch, label. Scripts that compare these with literals are not portable.
An unsupported `$`-constant from a reserved family (`$ENGINE_PAR_FORMANT_TALK`) compiles to a
distinct value that the command receiving it logs by name.

**Events.**
- Event ids are positive, from 1, and never reused while the event lives. The engine keeps at
  most 4096 events (released ones without running callbacks go first) and 4096 waiting
  callbacks; past that a callback is stopped and logged.
- Notes started with `play_note()` run none of this script's callbacks (§3.1).
- Duration: −1 ties the note to the callback's own event (it ends with it); 0 plays until
  `note_off()`; a positive duration is converted to samples rounding up; other negative values
  play like 0 and are logged.
- Tune, volume and pan are kept per event and sent to the host as **absolute** values: tune =
  the note's own tuning + the script's millicents; volume = the script's millidecibels, minus
  the zone's volume while the zone flag is off (mode 0 ignores the zone, ksp.md §3.4); pan
  likewise. The zone is the first zone of the instrument whose keys and velocities cover the
  note in a group it may play.
- `change_note()`, `change_velo()`, `allow_group()` and `disallow_group()` move the voice only
  before the callback's first `wait()`; after it they change the event's values only.
- `ignore_event()` acts on the callback's own event before its first `wait()`. In `on note`
  the note does not play; in `on release` the release is ignored and the note sounds on until
  a `note_off()`, which then runs `on release` again.
- `$EVENT_PAR_PLAY_POS` is rendered time since the event began; `$EVENT_PAR_ZONE_ID` is −1
  before the voice starts.

**Widgets and persistence.**
- Every declared variable gets a UI id, 32768 + its position among all declarations.
- A widget is bound to the instrument control whose name is its variable name without the
  prefix (exact, else ignoring case). `on ui_controls` runs before the widget's own
  `on ui_control`.
- End of `on init`, in one budget: restore the saved persistent values (clamped to a widget's
  range) → bind the controls → run `on persistence_changed`. **A bound widget is its
  control** (Beast decision, M3b/T6, settling T5's known gap): it takes the control's value,
  clamped to its range (a menu: the entry at the control's index), on every start: a load, a
  re-apply of the script, a rebuild after an instrument edit, a transport reset. What `on init`
  or a saved persistent value gave it is replaced, and no control is moved, so the panel and
  the sound never disagree. The saved persistent values restore widgets without a control and
  plain variables. The script's own value reaches a control only where Beast makes the
  control from the widget (`sampler.import`, `sampler.script_set`: the control starts at the
  widget's value after `on init`). Assigning a widget inside `on init` moves no control; after
  it, the control follows (live only: the model keeps the person's value).
- A menu's control value is the selected entry's index; its variable is the entry's value.
- The persistent key is the variable name without its prefix. At most 65 536 values (variables
  and array cells) can be persistent. The values are reported after every callback that
  changed them and after each load; `sampler.script_persist` writes them into
  `InstrumentScript.persistent` (only when they differ). An `on init` that fails reports
  nothing, so saved values are never overwritten with defaults.
- **Settled (M3b/T6):** T5 let a widget that is not persistent start from its declaration on
  every load while the model's control kept its saved value; the rule above replaces that.
  A value the script itself gives a persistent bound widget after `on init` moves the control
  live only; a **save** writes it into the saved control (and the persistent value), so it
  comes back on reopen. That holds only while the script had been told the value the control
  has in the project: a control moved since the script's last report, or one that automation
  is moving, keeps the project's value. Until a save, a restart (rebuild after an instrument edit, re-apply)
  starts the widget from the model's control, and plain persistent variables from the last
  saved values (a save or `sampler.script_persist` writes them).
- **Widgets become controls (M3b/T6).** On `sampler.import` (a kept script) and on
  `sampler.script_set` with a KSP script, Beast runs `on init` without an instance
  (`ph_script::ksp::declared_widgets`) and makes one control per widget
  (`ph_sampler_formats::ksp_ui`), named by the variable without its prefix, kind by
  script-host.md §8: knob and slider over min…max (one display step per integer up to
  10 001 positions), default and value from the declaration and `set_control_par`, unit from
  `$KNOB_UNIT_*` (`_OCT` has none: a note), display name from `set_text` / `$CONTROL_PAR_TEXT`;
  a menu's labels are its entries and its value the selected index (a menu without entries is
  a note, not a control); buttons and switches 0…1; a label shows its text. A control that
  already has the name (exact, else ignoring case) is updated in place: its id, bindings and
  learned controller stay, its value is what the widget takes from it. Controls are never
  removed by a re-apply; the command lists the old script's names the new one no longer
  declares. A knob's display ratio and `$CONTROL_PAR_LABEL` have no place in the model (notes).
  Widgets without a control kind (`ui_table`, `ui_xy`, ...) are skipped notes with their line,
  in the import report or `sampler.script_set`'s output (`controls.skipped`). One undo step
  holds the script and its controls; a script that does not compile is stored and leaves the
  controls alone.
- **Generated skin (M3b/T6).** A script that places a widget (`$CONTROL_PAR_POS_X` or `_POS_Y`,
  pixels from the panel's top-left) gets a skin (haus-skin.md) with the built-in images: each
  placed widget where the script puts it, sized by `$CONTROL_PAR_WIDTH` / `_HEIGHT` or else the
  built-in frame (knob 64 × 64, slider 32 × 128, button and switch 64 × 32, menu 144 × 24, a
  label its grid units at 96 × 24 pixels a unit: Beast decisions, this spec gives no sizes);
  knobs and sliders get a caption below (18 pixels), buttons and switches show their name;
  unplaced widgets go in a row under the placed ones, hidden ones (any `$CONTROL_PAR_HIDE`) are
  left off; the panel is the widgets' extent plus a 16-pixel margin. It is marked
  `generated = "ksp"` in the skin; a re-apply rewrites or removes (no placed widget) only such a
  skin, never an imported or hand-made one, and `sampler.skin_set` drops the mark. Without a
  placed widget the generic panel shows the controls. `_GRID_*` parameters are not names this
  build knows (logged).
- `$CONTROL_PAR_ALLOW_AUTOMATION` and `$CONTROL_PAR_AUTOMATION_ID` can be set in `on init` only
  (logged otherwise); buttons are never automatable.
- `wait()` in `on init` and `on persistence_changed` does not pause; it is logged.

**Engine parameters (Part 5).** Instrument-level (group −1) volume, pan and tune apply to
every group as offsets added to the group's own; cutoff and resonance need a group whose
filter is in slot 0; attack and release act on the amplitude envelope (modulator slot 0); the
filter envelope (slot 1) is found by `get_mod_idx()` but its attack and release are logged as
unsupported. `get_mod_idx()` finds the names a native file gives the envelopes
(`Group.extra["ksp.amp_env"]`, `["ksp.filter_env"]`, haus-instrument.md). `get_engine_par()`
returns the last value set at that address, else the inverse curve of the model's value.

**Reset.** A transport reset makes a fresh instance: variables return to their declarations
and waiting callbacks are dropped; persistent values and control values carry over.

**Preprocessor.** Conditions are evaluated once at load; the directives met are reported in
one approximated line.

---

## Appendix A. Fixture list

Twenty-three small scripts by T1b, now in
[`crates/ph-script/tests/fixtures/ksp/`](../../crates/ph-script/tests/fixtures/ksp/) (moved by
M3b/T5, which added 24–26). Each header comment states
its input and the expected events in our words, and marks expectations that rest on a Beast
decision with **(B)**.

| File | Exercises |
|---|---|
| `01_declare_and_init.ksp` | every variable kind, array fill rule, constants, `message` |
| `02_integer_maths.ksp` | `+ - * / mod`, bitwise, `abs`, `sgn`, `inc`/`dec`, shifts |
| `03_real_maths.ksp` | reals, `real()`, `int()` truncation, rounding, `pow`, `sqrt` |
| `04_transpose_change_note.ksp` | `change_note` before any wait |
| `05_fixed_velocity.ksp` | `change_velo` |
| `06_add_fifth_play_note.ksp` | `play_note` with duration −1 |
| `07_ghost_filter_echo.ksp` | `ignore_event`, `exit`, `wait`, `play_note` with a fixed duration |
| `08_tune_modes.ksp` | `change_tune` absolute then relative |
| `09_vol_pan_modes.ksp` | `change_vol`, `change_pan`, modes 0/1/2 |
| `10_octave_double_release.ksp` | `on release`, `note_off`, polyphonic variable, `%NOTE_DURATION` |
| `11_ratchet_loop.ksp` | `while`, `continue`, `wait`, counter loop |
| `12_select_layers.ksp` | `select`/`case … to …`, `allow_group`, `disallow_group` |
| `13_functions.ksp` | `function`, `call`, `exit` inside a function |
| `14_event_pars.ksp` | `set_event_par`/`get_event_par`, free parameters |
| `15_marks.ksp` | `set_event_mark`, `by_marks`, `delete_event_mark` |
| `16_group_by_name.ksp` | `get_group_idx`, `$NI_NOT_FOUND` |
| `17_find_group_legacy.ksp` | deprecated `find_group` |
| `18_controller_swell.ksp` | `on controller`, `%CC`, `$CC_NUM`, `$ALL_EVENTS` |
| `19_ui_widgets.ksp` | the six widgets, `add_menu_item`, `on ui_control`, `make_persistent`, `on persistence_changed` |
| `20_control_pars.ksp` | `get_ui_id`, `set_control_par`, `set_control_par_str`, `get_control_par` |
| `21_engine_pars.ksp` | `set_engine_par` for the seven subset parameters, `get_mod_idx` |
| `22_unsupported_builtins.ksp` | unsupported commands, widgets and a callback (logging) |
| `23_unsupported_engine_par.ksp` | an engine parameter with no Beast equivalent (logging) |
| `24_random_wait.ksp` (T5) | `random()` and `wait()` together (seeded) |
| `25_overrun.ksp` (T5) | a callback past its budget; the script carries on |
| `26_sustain_pedal.ksp` (T5) | `ignore_event` in `on release`, `note_off` from `on controller` |
