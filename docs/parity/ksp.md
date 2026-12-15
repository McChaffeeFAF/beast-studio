# KSP parity tracker (M3b)

One row per callback, statement, command and built-in of NI's KSP reference manual for
Kontakt 8.0 ([K8], 9/2024), from its table of contents and chapters 5–7, 21, 22, 23, 25 and 26.
Large families of constants (engine parameters outside the subset, path constants and the like)
are one row per family. The language and the semantics are in
[`docs/formats/ksp.md`](../formats/ksp.md); the page column is K8's printed page.

Written by M3b/T1b (2026-12-14). M3b/T5 filled the last two columns (2026-12-15); the counts
are at the end.

- **M3b status:** **planned** = in the M3b named subset; **proposed** = not in the M3b.md
  list, but the subset implies it or a real script needs it, and `ksp.md` gives its
  semantics; **proposed (no spec yet)** = the same, but `ksp.md` does not yet describe it.
  **Proposed rows are out of scope until the orchestrator accepts them**; until then T5
  compiles them as unsupported (logged). An accepted "no spec yet" row needs its section
  written by a spec role first. **accepted (2026-12-15)** = a proposed row the owner accepted
  into M3b: T1b's fixtures already used proposed rows (`polyphonic`, `inc`/`dec`, `message`,
  `%NOTE_DURATION`, `exit`, `continue`, ...), so T5 implemented the 67 proposed rows that
  have a spec (61 supported, 6 approximated), and the owner accepted those 67 on 2026-12-15
  (recorded by M3b/T6). The 5 proposed rows T5 left logged (`stop_wait()`, `wait_ticks()`,
  `$DURATION_BAR`, the other `$DURATION_*`, `$NI_CALLBACK_TYPE`) and the 26 "no spec yet"
  rows stay proposed and logged. **planned (deprecated alias)** = an old name accepted with a
  deprecation note; **unsupported** = compiles, and is logged by name with its line when
  used (ksp.md Part 6). Rows noting a "deviation" (ksp.md Part 7) land as "approximated".
- **T5 result:** supported (date) / approximated (how) / logged.
- **Test:** the fixture(s) in
  [`crates/ph-script/tests/fixtures/ksp/`](../../crates/ph-script/tests/fixtures/ksp/) (`fNN` =
  fixture NN, tested in `ph-script/tests/ksp_fixtures.rs`, and through the engine in
  `ph-engine` `tests::m3b_ksp`) or the test name. `parity_rows_match_the_engine`
  (`ksp_fixtures.rs`) checks every row's name against what the engine supports or logs.

M3b criterion 4: every planned row has a fixture that renders to a reference, and every
unsupported row is logged with its line.



## Callbacks (ch. 3)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `on init` | callback | 7 | planned |  | supported (2026-12-15) | f01 |
| `on note` | callback | 10 | planned |  | supported (2026-12-15) | f04 |
| `on release` | callback | 16 | planned |  | supported (2026-12-15) | f10 |
| `on controller` | callback | 6 | planned | CC, pitch bend, channel pressure | supported (2026-12-15) | f18 |
| `on ui_control` | callback | 18 | planned | per widget | supported (2026-12-15) | f19 |
| `on persistence_changed` | callback | 13 | planned | after on init; snapshots | supported (2026-12-15) | f19 |
| `on ui_controls` | callback | 19 | accepted (2026-12-15) | runs before on ui_control | supported (2026-12-15) | f29 |
| `on ui_update` | callback | 22 | unsupported |  | logged | parity_rows_match_the_engine |
| `on poly_at` | callback | 15 | unsupported |  | logged | parity_rows_match_the_engine |
| `on rpn` | callback | 17 | unsupported |  | logged | parity_rows_match_the_engine |
| `on nrpn` | callback | 17 | unsupported |  | logged | parity_rows_match_the_engine |
| `on listener` | callback | 9 | unsupported |  | logged | parity_rows_match_the_engine |
| `on note_controller` | callback | 11 | unsupported | MIDI 2.0 per-note | logged | parity_rows_match_the_engine |
| `on async_complete` | callback | 4 | unsupported |  | logged | parity_rows_match_the_engine |
| `on pgs_changed` | callback | 14 | unsupported |  | logged | f22 |
| `on midi_in` | callback (multi script) | 347 | unsupported | multi scripts unsupported | logged | parity_rows_match_the_engine |

## Variables and declarations (ch. 4)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$ integer` | variable kind | 24 | planned | 32-bit signed | supported (2026-12-15) | f01 |
| `% integer array` | variable kind | 25 | planned | up to 1000000 cells | supported (2026-12-15) | f01 |
| `~ real` | variable kind | 26 | planned | 64-bit double | supported (2026-12-15) | f01 |
| `? real array` | variable kind | 27 | accepted (2026-12-15) | not in the M3b list | supported (2026-12-15) | f27 |
| `@ string` | variable kind | 28 | planned | up to 320 characters | supported (2026-12-15) | f01 |
| `! string array` | variable kind | 29 | planned |  | supported (2026-12-15) | f01 |
| `const $` | variable kind | 30 | planned |  | supported (2026-12-15) | f01 |
| `const ~` | variable kind | 31 | planned |  | supported (2026-12-15) | f01 |
| `polyphonic $` | variable kind | 32 | accepted (2026-12-15) | not in the M3b list; per-note state | supported (2026-12-15) | f07, f10, f11 |
| `make_persistent()` | command | 34 | planned |  | supported (2026-12-15) | f19 |
| `make_instr_persistent()` | command | 33 | accepted (2026-12-15) |  | approximated (as make_persistent: Beast has no snapshots) | f29 |
| `read_persistent_var()` | command | 35 | accepted (2026-12-15) | on init only | supported (2026-12-15) | f29 |
| `watch_var()` | command | 36 | unsupported | Creator Tools debugging | logged | parity_rows_match_the_engine |
| `watch_array_idx()` | command | 37 | unsupported | Creator Tools debugging | logged | parity_rows_match_the_engine |

## Operators and arithmetic (ch. 5)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `:=` | statement | 38 | planned |  | supported (2026-12-15) | f01 |
| `+ - * / and unary -` | operator | 38 | planned |  | supported (2026-12-15) | f02 |
| `abs()` | command | 38 | accepted (2026-12-15) |  | supported (2026-12-15) | f02, f27 |
| `signbit()` | command | 38 | accepted (2026-12-15) |  | supported (2026-12-15) | f02, f27 |
| `sgn()` | command | 38 | accepted (2026-12-15) |  | supported (2026-12-15) | f02 |
| `inc()` | command | 39 | accepted (2026-12-15) |  | supported (2026-12-15) | f02 |
| `dec()` | command | 39 | accepted (2026-12-15) |  | supported (2026-12-15) | f02 |
| `mod (integer)` | operator | 39 | planned |  | supported (2026-12-15) | f02 |
| `mod (real)` | operator | 40 | planned |  | supported (2026-12-15) | f27 |
| `exp()` | command | 40 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `exp2()` | command | 40 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `log()` | command | 40 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `log2()` | command | 40 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `log10()` | command | 40 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `pow()` | command | 40 | accepted (2026-12-15) |  | supported (2026-12-15) | f03 |
| `sqrt()` | command | 40 | accepted (2026-12-15) |  | supported (2026-12-15) | f03 |
| `cbrt()` | command | 40 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `ceil()` | command | 41 | accepted (2026-12-15) |  | supported (2026-12-15) | f03 |
| `floor()` | command | 41 | accepted (2026-12-15) |  | supported (2026-12-15) | f03 |
| `round()` | command | 41 | accepted (2026-12-15) |  | supported (2026-12-15) | f03 |
| `cos()` | command | 42 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `sin()` | command | 42 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `tan()` | command | 42 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `acos()` | command | 42 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `asin()` | command | 42 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `atan()` | command | 42 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `.and. .or. .xor. .not.` | operator | 43 | planned | bitwise | supported (2026-12-15) | f02 |
| `sh_left()` | command | 43 | accepted (2026-12-15) |  | supported (2026-12-15) | f02 |
| `sh_right()` | command | 43 | accepted (2026-12-15) |  | supported (2026-12-15) | f02 |
| `random()` | command | 44 | accepted (2026-12-15) | seeded per render | supported (2026-12-15) | f24 |
| `real()` | command | 45 | planned | integer to real | supported (2026-12-15) | f03 |
| `int()` | command | 46 | planned | real to integer, truncates | supported (2026-12-15) | f03 |
| `real_to_int()` | command (deprecated 7.1) | 368 | planned (deprecated alias) | alias of int() | supported (deprecated alias, logged once) | f31 |
| `int_to_real()` | command (deprecated 7.1) | 368 | planned (deprecated alias) | alias of real() | supported (deprecated alias, logged once) | f31 |
| `msb()` | command | 47 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `lsb()` | command | 48 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |
| `~NI_MATH_PI, ~NI_MATH_E` | constant | 286 | accepted (2026-12-15) |  | supported (2026-12-15) | f27 |

## Control statements and functions (ch. 6, 7)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `> < >= <= = #` | operator | 49 | planned |  | supported (2026-12-15) | f07, f10, f21 |
| `in_range()` | command | 49 | accepted (2026-12-15) |  | supported (2026-12-15) | f03, f27 |
| `and or xor not` | operator | 49 | planned |  | supported (2026-12-15) | f15, f31 |
| `if ... else ... end if` | statement | 51 | planned |  | supported (2026-12-15) | f07, f10 |
| `select ... case ... end select` | statement | 52 | planned | case x to y | supported (2026-12-15) | f12 |
| `while ... end while` | statement | 53 | planned | deviation: budget replaces the 10-million-pass stop (Part 7) | supported (2026-12-15) | f11 |
| `continue` | statement | 50 | accepted (2026-12-15) | inside while only | supported (2026-12-15) | f11 |
| `function ... end function` | statement | 54 | planned | no arguments, no return | supported (2026-12-15) | f13 |
| `call` | statement | 54 | planned |  | supported (2026-12-15) | f13 |
| `exit` | statement | 76 | accepted (2026-12-15) | ends callback or function | supported (2026-12-15) | f07, f13 |

## UI widgets (ch. 8)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `ui_button` | widget | 56 | planned | not automatable | supported (2026-12-15) | f19 |
| `ui_knob` | widget | 61 | planned |  | supported (2026-12-15) | f19 |
| `ui_label` | widget | 59 | planned |  | supported (2026-12-15) | f19 |
| `ui_menu` | widget | 62 | planned | needs add_menu_item | supported (2026-12-15) | f19 |
| `ui_slider` | widget | 65 | planned |  | supported (2026-12-15) | f19 |
| `ui_switch` | widget | 66 | planned |  | supported (2026-12-15) | f19 |
| `ui_file_selector` | widget | 57 | unsupported |  | logged | parity_rows_match_the_engine |
| `ui_level_meter` | widget | 60 | unsupported |  | logged | parity_rows_match_the_engine |
| `ui_mouse_area` | widget | 63 | unsupported |  | logged | parity_rows_match_the_engine |
| `ui_panel` | widget | 64 | unsupported |  | logged | parity_rows_match_the_engine |
| `ui_table` | widget | 67 | unsupported |  | logged | f22 |
| `ui_text_edit` | widget | 69 | unsupported |  | logged | parity_rows_match_the_engine |
| `ui_value_edit` | widget | 70 | unsupported |  | logged | parity_rows_match_the_engine |
| `ui_waveform` | widget | 71 | unsupported |  | logged | parity_rows_match_the_engine |
| `ui_wavetable` | widget | 72 | unsupported |  | logged | parity_rows_match_the_engine |
| `ui_xy` | widget | 73 | unsupported |  | logged | f22 |

## General commands (ch. 9)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `disable_logging()` | command | 75 | unsupported | accepted, no effect (Part 7) | logged | parity_rows_match_the_engine |
| `ignore_controller` | command | 77 | unsupported |  | logged | parity_rows_match_the_engine |
| `message()` | command | 78 | accepted (2026-12-15) | deviation: writes to the script log (Part 7) | supported (2026-12-15) | f01 |
| `note_off()` | command | 79 | planned | optional µs offset (K8); deviation: generated notes skip on release (Part 7) | approximated (no offset; on release runs inside the caller, ksp.md Part 7) | f10, f26 |
| `play_note()` | command | 81 | planned |  | approximated (no sample offset, ksp.md Part 7) | f06, f07, f10, f11 |
| `set_controller()` | command | 82 | unsupported |  | logged | f22 |
| `set_note_controller()` | command | 83 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_poly_at()` | command | 86 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_rpn()` | command | 88 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_nrpn()` | command | 88 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_snapshot_type()` | command | 89 | unsupported |  | logged | parity_rows_match_the_engine |

## Array commands (ch. 10)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `array_equal()` | command | 90 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `num_elements()` | command | 91 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `search()` | command | 92 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `sort()` | command | 94 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |

## Engine parameter commands (ch. 11)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `get_mod_idx()` | command | 96 | accepted (2026-12-15) | needed to address envelope attack/release | supported (2026-12-15) | f21 |
| `get_target_idx()` | command | 98 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_engine_par()` | command | 99 | accepted (2026-12-15) | returns the last value set | supported (2026-12-15) | f21 |
| `get_engine_par_disp()` | command | 101 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_engine_par_disp_ext()` | command | 103 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_voice_limit()` | command | 105 | unsupported |  | logged | parity_rows_match_the_engine |
| `output_channel_name()` | command | 106 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_engine_par()` | command | 107 | planned | seven parameters only (Part 5) | supported (the seven subset parameters; others logged) | f21, f23 |
| `set_voice_limit()` | command | 109 | unsupported |  | logged | parity_rows_match_the_engine |
| `find_mod()` | command (deprecated 7.1) | 368 | unsupported | not in K8 | logged | parity_rows_match_the_engine |
| `find_target()` | command (deprecated 7.1) | 368 | unsupported | not in K8 | logged | parity_rows_match_the_engine |

## Event commands (ch. 12)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `by_marks()` | command | 110 | planned |  | supported (2026-12-15) | f15 |
| `change_note()` | command | 111 | planned | on note, before first wait | supported (2026-12-15) | f04 |
| `change_pan()` | command | 112 | planned | modes 0/1/2 | supported (2026-12-15) | f09 |
| `change_tune()` | command | 113 | planned | millicents | supported (2026-12-15) | f08, f15 |
| `change_velo()` | command | 114 | planned | on note, before first wait | supported (2026-12-15) | f05 |
| `change_vol()` | command | 115 | planned | millidecibels, modes 0/1/2 | supported (2026-12-15) | f09, f18 |
| `delete_event_mark()` | command | 116 | accepted (2026-12-15) | companion of by_marks | supported (2026-12-15) | f15 |
| `event_status()` | command | 117 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `fade_in()` | command | 118 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `fade_out()` | command | 119 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `get_event_ids()` | command | 120 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `get_event_mark()` | command | 121 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `get_event_par()` | command | 122 | planned |  | supported (2026-12-15) | f14, f31 |
| `get_event_par_arr()` | command | 124 | unsupported |  | logged | parity_rows_match_the_engine |
| `ignore_event()` | command | 126 | planned |  | supported (2026-12-15) | f07, f11, f26 |
| `redirect_output()` | command | 127 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_event_mark()` | command | 128 | accepted (2026-12-15) | companion of by_marks | supported (2026-12-15) | f15 |
| `set_event_par()` | command | 129 | planned |  | supported (2026-12-15) | f14 |
| `set_event_par_arr()` | command | 131 | unsupported | custom parameters 4-15, allow-group array | logged | parity_rows_match_the_engine |
| `set_map_editor_event_color()` | command | 133 | unsupported |  | logged | parity_rows_match_the_engine |

## Group commands (ch. 13)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `allow_group()` | command | 134 | planned |  | approximated (the first 64 groups, ksp.md Part 7) | f12 |
| `disallow_group()` | command | 135 | planned |  | approximated (the first 64 groups, ksp.md Part 7) | f12, f16 |
| `get_group_idx()` | command | 136 | planned | replaces find_group (M3b.md name) | supported (2026-12-15) | f16 |
| `find_group()` | command (deprecated 7.1) | K6.7 p. 103 | planned (deprecated alias) | returns 0 when not found | supported (deprecated alias, logged once) | f17 |
| `get_purge_state()` | command | 137 | unsupported |  | logged | parity_rows_match_the_engine |
| `group_name()` | command | 138 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `purge_group()` | command | 139 | unsupported |  | logged | parity_rows_match_the_engine |

## Keyboard commands (ch. 14)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `get_key_color()` | command | 140 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `get_key_name()` | command | 141 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `get_key_triggerstate()` | command | 142 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `get_key_type()` | command | 143 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `get_keyrange_min_note()` | command | 144 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `get_keyrange_max_note()` | command | 145 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `get_keyrange_name()` | command | 146 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `set_key_color()` | command | 147 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `set_key_name()` | command | 149 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `set_key_pressed()` | command | 150 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `set_key_pressed_support()` | command | 151 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `set_key_type()` | command | 152 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `set_keyrange()` | command | 153 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |
| `remove_keyrange()` | command | 154 | unsupported | keyboard colouring: a later skin track | logged | parity_rows_match_the_engine |

## Load/save commands (ch. 15)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `get_folder()` | command | 156 | unsupported | file access | logged | parity_rows_match_the_engine |
| `load_array()` | command | 158 | unsupported | file access | logged | f22 |
| `load_array_str()` | command | 160 | unsupported | file access | logged | parity_rows_match_the_engine |
| `load_ir_sample()` | command | 162 | unsupported | file access | logged | parity_rows_match_the_engine |
| `save_array()` | command | 164 | unsupported | file access | logged | parity_rows_match_the_engine |
| `save_array_str()` | command | 165 | unsupported | file access | logged | parity_rows_match_the_engine |
| `save_midi_file()` | command | 167 | unsupported | file access | logged | parity_rows_match_the_engine |
| `load_midi_file()` | command | 4 (named in an example only) | unsupported | file access | logged | parity_rows_match_the_engine |

## MIDI object commands (ch. 16)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `by_marks() (MIDI objects)` | command | 170 | unsupported |  | logged | parity_rows_match_the_engine |
| `by_track()` | command | 171 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_copy_export_area()` | command | 172 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_buffer_size()` | command | 173 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_event_par()` | command | 174 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_first()` | command | 175 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_id()` | command | 176 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_last()` | command | 177 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_last_filename()` | command | 178 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_mark()` | command | 180 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_next()` | command | 181 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_next_at()` | command | 182 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_num_tracks()` | command | 183 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_prev()` | command | 184 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_prev_at()` | command | 185 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_insert_event()` | command | 186 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_insert_file()` | command | 187 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_remove_event()` | command | 189 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_reset()` | command | 190 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_set_buffer_size()` | command | 191 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_set_event_par()` | command | 192 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_set_export_area()` | command | 193 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_set_mark()` | command | 195 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_set_num_export_areas()` | command | 196 | unsupported |  | logged | parity_rows_match_the_engine |
| `mf_get_channel(), mf_get_command(), mf_get_byte_one(), mf_get_byte_two(), mf_get_pos(), mf_get_track_idx(), mf_set_channel(), mf_set_command(), mf_set_byte_one(), mf_set_byte_two(), mf_set_pos() (named in the Kontakt 5 history only)` | command | 392 | unsupported |  | logged | parity_rows_match_the_engine |

## Music information retrieval (ch. 17)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `detect_key()` | command | 198 | unsupported |  | logged | parity_rows_match_the_engine |
| `detect_pitch()` | command | 199 | unsupported |  | logged | parity_rows_match_the_engine |
| `detect_loudness()` | command | 200 | unsupported |  | logged | parity_rows_match_the_engine |
| `detect_peak()` | command | 201 | unsupported |  | logged | parity_rows_match_the_engine |
| `detect_rms()` | command | 202 | unsupported |  | logged | parity_rows_match_the_engine |
| `detect_tempo()` | command | 203 | unsupported |  | logged | parity_rows_match_the_engine |
| `detect_sample_type()` | command | 204 | unsupported |  | logged | parity_rows_match_the_engine |
| `detect_drum_type()` | command | 205 | unsupported |  | logged | parity_rows_match_the_engine |
| `detect_instrument_type()` | command | 206 | unsupported |  | logged | parity_rows_match_the_engine |

## Time-related commands (ch. 18)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `change_listener_par()` | command | 210 | unsupported |  | logged | parity_rows_match_the_engine |
| `ms_to_ticks()` | command | 211 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_listener()` | command | 212 | unsupported |  | logged | parity_rows_match_the_engine |
| `stop_wait()` | command | 213 | proposed |  | logged (proposed; not implemented in T5) | parity_rows_match_the_engine |
| `reset_ksp_timer` | command | 214 | accepted (2026-12-15) | timer counts rendered time | supported (2026-12-15) | f29 |
| `ticks_to_ms()` | command | 215 | unsupported |  | logged | parity_rows_match_the_engine |
| `wait()` | command | 216 | planned | microseconds -> sample time | supported (2026-12-15) | f07, f08, f11, f24 |
| `wait_async()` | command | 217 | unsupported |  | logged | parity_rows_match_the_engine |
| `wait_ticks()` | command | 218 | proposed | 960 ticks per quarter | logged (proposed; the host has no tempo for scripts yet) | parity_rows_match_the_engine |

## User interface commands (ch. 19)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `add_menu_item()` | command | 219 | accepted (2026-12-15) | needed by ui_menu; on init only | supported (2026-12-15) | f19, f29 |
| `add_text_line()` | command | 220 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `attach_level_meter()` | command | 221 | unsupported |  | logged | parity_rows_match_the_engine |
| `attach_zone()` | command | 223 | unsupported |  | logged | parity_rows_match_the_engine |
| `expose_controls` | command | 224 | unsupported | Komplete UI | logged | parity_rows_match_the_engine |
| `fs_get_filename()` | command | 225 | unsupported |  | logged | parity_rows_match_the_engine |
| `fs_navigate()` | command | 226 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_control_par()` | command | 227 | accepted (2026-12-15) |  | supported (2026-12-15) | f20, f29 |
| `get_control_par_str()` | command | 227 | accepted (2026-12-15) |  | supported (2026-12-15) | f20, f29, f31 |
| `get_control_par_arr()` | command | 228 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_control_par_real_arr()` | command | 368 | unsupported | XY pad | logged | parity_rows_match_the_engine |
| `get_font_id()` | command | 230 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_menu_item_str()` | command | 231 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `get_menu_item_value()` | command | 232 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `get_menu_item_visibility()` | command | 233 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_ui_id()` | command | 234 | accepted (2026-12-15) | needed by set_control_par | supported (2026-12-15) | f20 |
| `get_ui_wf_property()` | command | 235 | unsupported |  | logged | parity_rows_match_the_engine |
| `hide_part()` | command | 236 | unsupported |  | logged | parity_rows_match_the_engine |
| `load_komplete_ui()` | command | 237 | unsupported |  | logged | parity_rows_match_the_engine |
| `load_performance_view()` | command | 238 | unsupported |  | logged | parity_rows_match_the_engine |
| `make_perfview` | command | 239 | unsupported |  | logged | parity_rows_match_the_engine |
| `move_control()` | command | 240 | unsupported |  | logged | parity_rows_match_the_engine |
| `move_control_px()` | command | 241 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_control_help()` | command | 242 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_control_par()` | command | 243 | planned | the parameters of Part 4.3 | supported (2026-12-15) | f20, f29 |
| `set_control_par_str()` | command | 243 | accepted (2026-12-15) |  | supported (2026-12-15) | f20, f31 |
| `set_control_par_arr()` | command | 244 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_control_par_str_arr()` | command | 294 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_control_par_real_arr()` | command | 368 | unsupported | XY pad | logged | parity_rows_match_the_engine |
| `set_knob_defval()` | command | 245 | accepted (2026-12-15) |  | supported (2026-12-15) | f19 |
| `set_knob_label()` | command | 246 | accepted (2026-12-15) |  | supported (2026-12-15) | f29 |
| `set_knob_unit()` | command | 247 | accepted (2026-12-15) |  | supported (2026-12-15) | f19 |
| `set_menu_item_str()` | command | 248 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `set_menu_item_value()` | command | 249 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `set_menu_item_visibility()` | command | 250 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_table_steps_shown()` | command | 251 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_script_title()` | command | 252 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_skin_offset()` | command | 253 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_text()` | command | 254 | accepted (2026-12-15) |  | supported (2026-12-15) | f19 |
| `set_ui_color()` | command | 255 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_ui_height()` | command | 256 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_ui_height_px()` | command | 257 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_ui_width_px()` | command | 258 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_ui_wf_property()` | command | 259 | unsupported |  | logged | parity_rows_match_the_engine |

## Zone commands (ch. 20)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `find_zone()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_sample_length()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `num_slices_zone()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `zone_slice_length()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `zone_slice_start()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `zone_slice_idx_loop_start()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `zone_slice_idx_loop_end()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `zone_slice_loop_count()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `dont_use_machine_mode()` | command | 261 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_loop_par()` | command | 262 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_num_zones()` | command | 263 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_sample()` | command | 264 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_sel_zones_idx()` | command | 265 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_zone_id()` | command | 267 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_zone_par()` | command | 268 | unsupported |  | logged | parity_rows_match_the_engine |
| `get_zone_status()` | command | 269 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_loop_par()` | command | 270 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_num_user_zones()` | command | 271 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_sample()` | command | 272 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_zone_par()` | command | 273 | unsupported |  | logged | parity_rows_match_the_engine |
| `is_zone_empty() (deprecated 7.1)` | command | 368 | unsupported |  | logged | parity_rows_match_the_engine |

## Built-in variables and constants (ch. 21)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$EVENT_ID` | variable | 277 | planned |  | supported (2026-12-15) | f04 |
| `$EVENT_NOTE` | variable | 277 | planned |  | supported (2026-12-15) | f04 |
| `$EVENT_VELOCITY` | variable | 277 | planned |  | supported (2026-12-15) | f05 |
| `$ALL_EVENTS` | constant | 277 | planned |  | supported (2026-12-15) | f18 |
| `$ALL_GROUPS` | constant | 277 | planned |  | supported (2026-12-15) | f12 |
| `$MARK_1 ... $MARK_28` | constant | 277 | planned |  | supported (2026-12-15) | f15, f31 |
| `%CC[]` | variable | 277 | planned |  | supported (2026-12-15) | f15, f18 |
| `$CC_NUM` | variable | 277 | planned |  | supported (2026-12-15) | f18 |
| `%CC_TOUCHED[]` | variable | 277 | accepted (2026-12-15) |  | supported (2026-12-15) | f28 |
| `$VCC_PITCH_BEND, $VCC_MONO_AT` | constant | 279 | planned |  | supported (2026-12-15) | f28 |
| `$VNC_PITCH_BEND` | constant | 279 | unsupported |  | logged | parity_rows_match_the_engine |
| `$EVENT_PAR_0 ... $EVENT_PAR_3` | constant | 278 | planned |  | supported (2026-12-15) | f14, f28, f31 |
| `$EVENT_PAR_VOLUME, _PAN, _TUNE, _NOTE, _VELOCITY` | constant | 278 | planned |  | supported (2026-12-15) | f14, f31 |
| `$EVENT_PAR_REL_VELOCITY, _MIDI_CHANNEL` | constant | 278 | planned |  | supported (MIDI channel is always 0) | f31 |
| `$EVENT_PAR_SOURCE, _PLAY_POS, _ZONE_ID` | constant | 278 | planned | read-only | supported (play position in rendered time) | f14, f31 |
| `$EVENT_PAR_ALLOW_GROUP, _CUSTOM, _MOD_VALUE_ID, _MOD_VALUE_EX_ID` | constant | 278 | unsupported | array forms | logged | parity_rows_match_the_engine |
| `$EVENT_PAR_MIDI_COMMAND, _MIDI_BYTE_1, _MIDI_BYTE_2` | constant | 278 | unsupported | multi script | logged | parity_rows_match_the_engine |
| `$EVENT_PAR_POS, _NOTE_LENGTH, _ID, _TRACK_NR` | constant | 278 | unsupported | MIDI objects | logged | parity_rows_match_the_engine |
| `%EVENT_PAR[]` | variable | 278 | accepted (2026-12-15) |  | supported (2026-12-15) | f28 |
| `$EVENT_STATUS_INACTIVE, $EVENT_STATUS_NOTE_QUEUE` | constant | 278 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `$EVENT_STATUS_MIDI_QUEUE` | constant | 278 | unsupported | multi script | logged | parity_rows_match_the_engine |
| `%GROUPS_AFFECTED[]` | variable | 279 | unsupported |  | logged | parity_rows_match_the_engine |
| `$NOTE_HELD` | variable | 279 | accepted (2026-12-15) |  | supported (2026-12-15) | f28 |
| `%KEY_DOWN[]` | variable | 279 | accepted (2026-12-15) |  | supported (2026-12-15) | f28 |
| `%KEY_DOWN_OCT[]` | variable | 280 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `%POLY_AT[], $POLY_AT_NUM` | variable | 279 | unsupported |  | logged | parity_rows_match_the_engine |
| `$RPN_ADDRESS, $RPN_VALUE` | variable | 279 | unsupported |  | logged | parity_rows_match_the_engine |
| `$CURRENT_EVENT` | variable | 277 | unsupported | MIDI objects | logged | parity_rows_match_the_engine |
| `$CURRENT_SCRIPT_SLOT` | variable | 275 | accepted (2026-12-15) | always 0 | supported (always 0: one script per instrument) | f28 |
| `%GROUPS_SELECTED[], $REF_GROUP_IDX` | variable | 275-276 | unsupported | edit view | logged | parity_rows_match_the_engine |
| `$NI_ASYNC_EXIT_STATUS, $NI_ASYNC_ID` | variable | 275 | unsupported |  | logged | parity_rows_match_the_engine |
| `$NI_BUS_OFFSET` | constant | 275 | unsupported | buses | logged | parity_rows_match_the_engine |
| `$NUM_GROUPS` | variable | 275 | accepted (2026-12-15) |  | supported (2026-12-15) | f28 |
| `$NUM_ZONES` | variable | 275 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `$NUM_OUTPUT_CHANNELS` | variable | 275 | unsupported |  | logged | parity_rows_match_the_engine |
| `$PLAYED_VOICES_INST, $PLAYED_VOICES_TOTAL` | variable | 275 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `$GET_FOLDER_* path constants` | constant | 276 | unsupported | file access | logged | parity_rows_match_the_engine |
| `$NI_VL_TMPRO_*` | constant | 276 | unsupported |  | logged | parity_rows_match_the_engine |
| `$NI_DATE_*, $NI_TIME_*` | variable | 281 | unsupported | wall clock (non-deterministic) | logged | parity_rows_match_the_engine |
| `$DISTANCE_BAR_START` | variable | 281 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `$DURATION_BAR` | variable | 281 | proposed |  | logged (proposed; the host has no tempo for scripts yet) | parity_rows_match_the_engine |
| `$DURATION_QUARTER and the other $DURATION_*` | variable | 281 | proposed |  | logged (proposed; the host has no tempo for scripts yet) | parity_rows_match_the_engine |
| `$ENGINE_UPTIME` | variable | 281 | accepted (2026-12-15) | rendered time | supported (rendered time) | f29 |
| `$KSP_TIMER` | variable | 282 | accepted (2026-12-15) | deviation: rendered time, not CPU clock (Part 7) | approximated (rendered time, ksp.md Part 7) | f29 |
| `$NI_SONG_POSITION` | variable | 282 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `$NI_TRANSPORT_RUNNING` | variable | 282 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `$SIGNATURE_NUM, $SIGNATURE_DENOM` | variable | 282 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `$NI_SYNC_UNIT_*` | constant | 282 | unsupported | tempo-synced engine parameters | logged | parity_rows_match_the_engine |
| `%NOTE_DURATION[]` | variable | 283 | accepted (2026-12-15) |  | supported (rendered time) | f10 |
| `$NI_BAR_START_POSITION` | variable | 283 | proposed (no spec yet) |  | logged (no spec yet) | parity_rows_match_the_engine |
| `$NI_CALLBACK_ID` | variable | 284 | accepted (2026-12-15) |  | supported (2026-12-15) | f29 |
| `$NI_CALLBACK_TYPE and $NI_CB_TYPE_*` | variable | 284 | proposed |  | logged (proposed; ksp.md does not name the type values) | parity_rows_match_the_engine |
| `$KNOB_UNIT_*` | constant | 284 | accepted (2026-12-15) |  | supported (2026-12-15) | f19 |
| `$NI_UI_ID` | variable | 284 | accepted (2026-12-15) |  | supported (2026-12-15) | f29 |
| `$NI_SIGNAL_*` | constant | 285 | unsupported | listener | logged | parity_rows_match_the_engine |
| `$NI_KONTAKT_IS_HEADLESS` | variable | 285 | proposed (no spec yet) | 0 | logged (no spec yet) | parity_rows_match_the_engine |
| `$NI_KONTAKT_IS_STANDALONE` | variable | 285 | proposed (no spec yet) | 0 | logged (no spec yet) | parity_rows_match_the_engine |
| `$NI_NOT_FOUND` | constant | 136 | planned |  | supported (2026-12-15) | f16, f21 |

## Control parameters (ch. 22)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$CONTROL_PAR_VALUE` | control parameter | 291 | planned |  | supported (2026-12-15) | f20 |
| `$CONTROL_PAR_DEFAULT_VALUE` | control parameter | 291 | planned |  | supported (2026-12-15) | f20 |
| `$CONTROL_PAR_MIN_VALUE, _MAX_VALUE` | control parameter | 291 | planned | get only | supported (2026-12-15) | f20 |
| `$CONTROL_PAR_LABEL` | control parameter | 292 | planned |  | supported (2026-12-15) | f20, f29 |
| `$CONTROL_PAR_TEXT` | control parameter | 292 | planned |  | supported (2026-12-15) | f19, f31 |
| `$CONTROL_PAR_UNIT` | control parameter | 292 | planned |  | supported (2026-12-15) | f19, f31 |
| `$CONTROL_PAR_HELP` | control parameter | 292 | planned |  | supported (2026-12-15) | f31 |
| `$CONTROL_PAR_SHORT_NAME` | control parameter | 292 | planned |  | supported (2026-12-15) | f31 |
| `$CONTROL_PAR_IDENTIFIER` | control parameter | 292 | planned | get_control_par_str only | supported (2026-12-15) | f29 |
| `$CONTROL_PAR_AUTOMATION_NAME` | control parameter | 294 | planned |  | supported (2026-12-15) | f20 |
| `$CONTROL_PAR_ALLOW_AUTOMATION` | control parameter | 294 | planned | on init only | supported (2026-12-15) | f29 |
| `$CONTROL_PAR_AUTOMATION_ID` | control parameter | 294 | planned | on init only | supported (2026-12-15) | f31 |
| `$CONTROL_PAR_CUSTOM_ID` | control parameter | 287 | planned |  | supported (2026-12-15) | f29 |
| `$CONTROL_PAR_TYPE` | control parameter | 287 | planned | get only | supported (2026-12-15) | f29 |
| `$CONTROL_PAR_HIDE and $HIDE_*` | control parameter | 288 | planned |  | approximated (stored for T6; $HIDE_PART_BG/_VALUE only) | f29 |
| `$CONTROL_PAR_POS_X/_Y, _WIDTH, _HEIGHT, _GRID_*` | control parameter | 288 | planned | skin hints | approximated (stored for T6; _GRID_* logged) | f29, f31 |
| `$CONTROL_PAR_NUM_ITEMS, _SELECTED_ITEM_IDX` | control parameter | 298 | planned | menu, get only | supported (2026-12-15) | f29 |
| `$CONTROL_PAR_NONE` | control parameter | 287 | planned | no effect | supported (2026-12-15) | f31 |
| `all other $CONTROL_PAR_* (pictures, fonts, colours, Z layer, key modifiers, mouse behaviour, per-widget parameters of unsupported widgets)` | control parameter | 289-302 | unsupported | logged, ignored | logged | parity_rows_match_the_engine |
| `$INST_ICON_ID, $INST_WALLPAPER_ID` | constant | 296 | unsupported |  | logged | parity_rows_match_the_engine |

## Engine parameters (ch. 23)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$ENGINE_PAR_VOLUME` | engine parameter | 305 | planned |  | supported (2026-12-15) | f21 |
| `$ENGINE_PAR_PAN` | engine parameter | 305 | planned |  | supported (2026-12-15) | f21 |
| `$ENGINE_PAR_TUNE` | engine parameter | 305 | planned |  | supported (2026-12-15) | f21, f23 |
| `$ENGINE_PAR_CUTOFF` | engine parameter | 309 | planned |  | supported (2026-12-15) | f21 |
| `$ENGINE_PAR_RESONANCE` | engine parameter | 309 | planned |  | supported (2026-12-15) | f21 |
| `$ENGINE_PAR_ATTACK` | engine parameter | 332 | planned | AHDSR | supported (2026-12-15) | f21 |
| `$ENGINE_PAR_RELEASE` | engine parameter | 332 | planned | AHDSR | supported (2026-12-15) | f21 |
| `other instrument/amplifier parameters (phase invert, LR swap, post-FX slot, output channel, voice group)` | engine parameter | 305 | unsupported |  | logged | parity_rows_match_the_engine |
| `Source-module parameters (modes, HQI, Time Machine, Wavetable, S1200)` | engine parameter | 306-308 | unsupported |  | logged | parity_rows_match_the_engine |
| `other filter and EQ parameters` | engine parameter | 309-310 | unsupported |  | logged | parity_rows_match_the_engine |
| `insert effects (dynamics, amps, stomps, lo-fi, tape, modulation, mangling, spatial, utilities)` | engine parameter | 311-326 | unsupported |  | logged | parity_rows_match_the_engine |
| `send effects (delay, reverb, modulation, utilities)` | engine parameter | 327-331 | unsupported |  | logged | parity_rows_match_the_engine |
| `modulation parameters other than AHDSR attack/release (intensity, bypass, retrigger, DBD, Flex, envelope follower, LFO, step, glide, *_UNIT)` | engine parameter | 332-334 | unsupported |  | logged | parity_rows_match_the_engine |
| `module types and subtypes, group start options` | engine parameter | 335-339 | unsupported |  | logged | parity_rows_match_the_engine |

## Zone parameters (ch. 24)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$ZONE_PAR_*, $LOOP_PAR_*, sample parameters` | zone parameter | 340-344 | unsupported |  | logged | parity_rows_match_the_engine |

## Multi script (ch. 25)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `multi scripts as a whole` | script kind | 345 | unsupported | refused with one log line | logged | parity_rows_match_the_engine |
| `ignore_midi` | command | 346 | unsupported |  | logged | parity_rows_match_the_engine |
| `set_midi()` | command | 348 | unsupported |  | logged | parity_rows_match_the_engine |
| `$MIDI_CHANNEL, $MIDI_COMMAND, $MIDI_BYTE_1, $MIDI_BYTE_2, $MIDI_COMMAND_*` | variable | 349 | unsupported |  | logged | parity_rows_match_the_engine |

## Advanced concepts (ch. 26)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `SET_CONDITION()` | preprocessor | 353 | accepted (2026-12-15) | text pass, one slot (ksp.md Part 6); approximated | approximated (evaluated once at load, logged) | f30 |
| `RESET_CONDITION()` | preprocessor | 353 | accepted (2026-12-15) | text pass, one slot (ksp.md Part 6); approximated | approximated (evaluated once at load, logged) | f30 |
| `USE_CODE_IF() ... END_USE_CODE` | preprocessor | 353 | accepted (2026-12-15) | text pass, one slot (ksp.md Part 6); approximated | approximated (evaluated once at load, logged) | f30 |
| `USE_CODE_IF_NOT() ... END_USE_CODE` | preprocessor | 353 | accepted (2026-12-15) | text pass, one slot (ksp.md Part 6); approximated | approximated (evaluated once at load, logged) | f30 |
| `NO_SYS_SCRIPT_GROUP_START, _PEDAL, _RLS_TRIG` | preprocessor symbol | 353 | unsupported |  | logged | parity_rows_match_the_engine |
| `reset_rls_trig_counter()` | command | 353 | unsupported |  | logged | parity_rows_match_the_engine |
| `will_never_terminate()` | command | 353 | unsupported |  | logged | parity_rows_match_the_engine |
| `pgs_create_key()` | command | 355 | unsupported |  | logged | parity_rows_match_the_engine |
| `pgs_key_exists()` | command | 355 | unsupported |  | logged | parity_rows_match_the_engine |
| `pgs_set_key_val()` | command | 355 | unsupported |  | logged | f22 |
| `pgs_get_key_val()` | command | 355 | unsupported |  | logged | parity_rows_match_the_engine |
| `pgs_create_str_key()` | command | 356 | unsupported |  | logged | parity_rows_match_the_engine |
| `pgs_str_key_exists()` | command | 356 | unsupported |  | logged | parity_rows_match_the_engine |
| `pgs_set_str_key_val()` | command | 356 | unsupported |  | logged | parity_rows_match_the_engine |
| `pgs_get_str_key_val()` | command | 356 | unsupported |  | logged | parity_rows_match_the_engine |
| `Changing FX from KSP` | concept | 351 | unsupported | effect types | logged | parity_rows_match_the_engine |
| `Resource Container` | concept | 359 | unsupported |  | logged | parity_rows_match_the_engine |

---

Row count: 390 (90 planned, 67 accepted (2026-12-15), 5 proposed, 199 unsupported, 3 planned (deprecated alias), 26 proposed (no spec yet)).

## T5 result counts

- **approximated:** 12
- **logged:** 230
- **supported:** 148
- **rows:** 390
