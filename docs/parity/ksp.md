# KSP parity tracker (M3b)

One row per callback, statement, command and built-in of NI's KSP reference manual for
Kontakt 8.0 ([K8], 9/2024), from its table of contents and chapters 5–7, 21, 22, 23, 25 and 26.
Large families of constants (engine parameters outside the subset, path constants and the like)
are one row per family. The language and the semantics are in
[`docs/formats/ksp.md`](../formats/ksp.md); the page column is K8's printed page.

Written by M3b/T1b (2026-12-14). **T5 fills the last two columns** when a row lands:

- **M3b status:** **planned** = in the M3b named subset; **proposed** = not in the M3b.md
  list, but the subset implies it or a real script needs it, and `ksp.md` gives its
  semantics; **proposed (no spec yet)** = the same, but `ksp.md` does not yet describe it.
  **Proposed rows are out of scope until the orchestrator accepts them**; until then T5
  compiles them as unsupported (logged). An accepted "no spec yet" row needs its section
  written by a spec role first. **planned (deprecated alias)** = an old name accepted with a
  deprecation note; **unsupported** = compiles, and is logged by name with its line when
  used (ksp.md Part 6). Rows noting a "deviation" (ksp.md Part 7) land as "approximated".
- **T5 result:** supported (date) / approximated (how) / logged.
- **Test:** the fixture(s) in [`docs/formats/ksp-fixtures/`](../formats/ksp-fixtures/) or the
  test name.

M3b criterion 4: every planned row has a fixture that renders to a reference, and every
unsupported row is logged with its line.



## Callbacks (ch. 3)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `on init` | callback | 7 | planned |  |  |  |
| `on note` | callback | 10 | planned |  |  |  |
| `on release` | callback | 16 | planned |  |  |  |
| `on controller` | callback | 6 | planned | CC, pitch bend, channel pressure |  |  |
| `on ui_control` | callback | 18 | planned | per widget |  |  |
| `on persistence_changed` | callback | 13 | planned | after on init; snapshots |  |  |
| `on ui_controls` | callback | 19 | proposed | runs before on ui_control |  |  |
| `on ui_update` | callback | 22 | unsupported |  |  |  |
| `on poly_at` | callback | 15 | unsupported |  |  |  |
| `on rpn` | callback | 17 | unsupported |  |  |  |
| `on nrpn` | callback | 17 | unsupported |  |  |  |
| `on listener` | callback | 9 | unsupported |  |  |  |
| `on note_controller` | callback | 11 | unsupported | MIDI 2.0 per-note |  |  |
| `on async_complete` | callback | 4 | unsupported |  |  |  |
| `on pgs_changed` | callback | 14 | unsupported |  |  |  |
| `on midi_in` | callback (multi script) | 347 | unsupported | multi scripts unsupported |  |  |

## Variables and declarations (ch. 4)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$ integer` | variable kind | 24 | planned | 32-bit signed |  |  |
| `% integer array` | variable kind | 25 | planned | up to 1000000 cells |  |  |
| `~ real` | variable kind | 26 | planned | 64-bit double |  |  |
| `? real array` | variable kind | 27 | proposed | not in the M3b list |  |  |
| `@ string` | variable kind | 28 | planned | up to 320 characters |  |  |
| `! string array` | variable kind | 29 | planned |  |  |  |
| `const $` | variable kind | 30 | planned |  |  |  |
| `const ~` | variable kind | 31 | planned |  |  |  |
| `polyphonic $` | variable kind | 32 | proposed | not in the M3b list; per-note state |  |  |
| `make_persistent()` | command | 34 | planned |  |  |  |
| `make_instr_persistent()` | command | 33 | proposed |  |  |  |
| `read_persistent_var()` | command | 35 | proposed | on init only |  |  |
| `watch_var()` | command | 36 | unsupported | Creator Tools debugging |  |  |
| `watch_array_idx()` | command | 37 | unsupported | Creator Tools debugging |  |  |

## Operators and arithmetic (ch. 5)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `:=` | statement | 38 | planned |  |  |  |
| `+ - * / and unary -` | operator | 38 | planned |  |  |  |
| `abs()` | command | 38 | proposed |  |  |  |
| `signbit()` | command | 38 | proposed |  |  |  |
| `sgn()` | command | 38 | proposed |  |  |  |
| `inc()` | command | 39 | proposed |  |  |  |
| `dec()` | command | 39 | proposed |  |  |  |
| `mod (integer)` | operator | 39 | planned |  |  |  |
| `mod (real)` | operator | 40 | planned |  |  |  |
| `exp()` | command | 40 | proposed |  |  |  |
| `exp2()` | command | 40 | proposed |  |  |  |
| `log()` | command | 40 | proposed |  |  |  |
| `log2()` | command | 40 | proposed |  |  |  |
| `log10()` | command | 40 | proposed |  |  |  |
| `pow()` | command | 40 | proposed |  |  |  |
| `sqrt()` | command | 40 | proposed |  |  |  |
| `cbrt()` | command | 40 | proposed |  |  |  |
| `ceil()` | command | 41 | proposed |  |  |  |
| `floor()` | command | 41 | proposed |  |  |  |
| `round()` | command | 41 | proposed |  |  |  |
| `cos()` | command | 42 | proposed |  |  |  |
| `sin()` | command | 42 | proposed |  |  |  |
| `tan()` | command | 42 | proposed |  |  |  |
| `acos()` | command | 42 | proposed |  |  |  |
| `asin()` | command | 42 | proposed |  |  |  |
| `atan()` | command | 42 | proposed |  |  |  |
| `.and. .or. .xor. .not.` | operator | 43 | planned | bitwise |  |  |
| `sh_left()` | command | 43 | proposed |  |  |  |
| `sh_right()` | command | 43 | proposed |  |  |  |
| `random()` | command | 44 | proposed | seeded per render |  |  |
| `real()` | command | 45 | planned | integer to real |  |  |
| `int()` | command | 46 | planned | real to integer, truncates |  |  |
| `real_to_int()` | command (deprecated 7.1) | 368 | planned (deprecated alias) | alias of int() |  |  |
| `int_to_real()` | command (deprecated 7.1) | 368 | planned (deprecated alias) | alias of real() |  |  |
| `msb()` | command | 47 | proposed |  |  |  |
| `lsb()` | command | 48 | proposed |  |  |  |
| `~NI_MATH_PI, ~NI_MATH_E` | constant | 286 | proposed |  |  |  |

## Control statements and functions (ch. 6, 7)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `> < >= <= = #` | operator | 49 | planned |  |  |  |
| `in_range()` | command | 49 | proposed |  |  |  |
| `and or xor not` | operator | 49 | planned |  |  |  |
| `if ... else ... end if` | statement | 51 | planned |  |  |  |
| `select ... case ... end select` | statement | 52 | planned | case x to y |  |  |
| `while ... end while` | statement | 53 | planned | deviation: budget replaces the 10-million-pass stop (Part 7) |  |  |
| `continue` | statement | 50 | proposed | inside while only |  |  |
| `function ... end function` | statement | 54 | planned | no arguments, no return |  |  |
| `call` | statement | 54 | planned |  |  |  |
| `exit` | statement | 76 | proposed | ends callback or function |  |  |

## UI widgets (ch. 8)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `ui_button` | widget | 56 | planned | not automatable |  |  |
| `ui_knob` | widget | 61 | planned |  |  |  |
| `ui_label` | widget | 59 | planned |  |  |  |
| `ui_menu` | widget | 62 | planned | needs add_menu_item |  |  |
| `ui_slider` | widget | 65 | planned |  |  |  |
| `ui_switch` | widget | 66 | planned |  |  |  |
| `ui_file_selector` | widget | 57 | unsupported |  |  |  |
| `ui_level_meter` | widget | 60 | unsupported |  |  |  |
| `ui_mouse_area` | widget | 63 | unsupported |  |  |  |
| `ui_panel` | widget | 64 | unsupported |  |  |  |
| `ui_table` | widget | 67 | unsupported |  |  |  |
| `ui_text_edit` | widget | 69 | unsupported |  |  |  |
| `ui_value_edit` | widget | 70 | unsupported |  |  |  |
| `ui_waveform` | widget | 71 | unsupported |  |  |  |
| `ui_wavetable` | widget | 72 | unsupported |  |  |  |
| `ui_xy` | widget | 73 | unsupported |  |  |  |

## General commands (ch. 9)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `disable_logging()` | command | 75 | unsupported | accepted, no effect (Part 7) |  |  |
| `ignore_controller` | command | 77 | unsupported |  |  |  |
| `message()` | command | 78 | proposed | deviation: writes to the script log (Part 7) |  |  |
| `note_off()` | command | 79 | planned | optional µs offset (K8); deviation: generated notes skip on release (Part 7) |  |  |
| `play_note()` | command | 81 | planned |  |  |  |
| `set_controller()` | command | 82 | unsupported |  |  |  |
| `set_note_controller()` | command | 83 | unsupported |  |  |  |
| `set_poly_at()` | command | 86 | unsupported |  |  |  |
| `set_rpn()` | command | 88 | unsupported |  |  |  |
| `set_nrpn()` | command | 88 | unsupported |  |  |  |
| `set_snapshot_type()` | command | 89 | unsupported |  |  |  |

## Array commands (ch. 10)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `array_equal()` | command | 90 | proposed (no spec yet) |  |  |  |
| `num_elements()` | command | 91 | proposed (no spec yet) |  |  |  |
| `search()` | command | 92 | proposed (no spec yet) |  |  |  |
| `sort()` | command | 94 | proposed (no spec yet) |  |  |  |

## Engine parameter commands (ch. 11)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `get_mod_idx()` | command | 96 | proposed | needed to address envelope attack/release |  |  |
| `get_target_idx()` | command | 98 | unsupported |  |  |  |
| `get_engine_par()` | command | 99 | proposed | returns the last value set |  |  |
| `get_engine_par_disp()` | command | 101 | unsupported |  |  |  |
| `get_engine_par_disp_ext()` | command | 103 | unsupported |  |  |  |
| `get_voice_limit()` | command | 105 | unsupported |  |  |  |
| `output_channel_name()` | command | 106 | unsupported |  |  |  |
| `set_engine_par()` | command | 107 | planned | seven parameters only (Part 5) |  |  |
| `set_voice_limit()` | command | 109 | unsupported |  |  |  |
| `find_mod()` | command (deprecated 7.1) | 368 | unsupported | not in K8 |  |  |
| `find_target()` | command (deprecated 7.1) | 368 | unsupported | not in K8 |  |  |

## Event commands (ch. 12)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `by_marks()` | command | 110 | planned |  |  |  |
| `change_note()` | command | 111 | planned | on note, before first wait |  |  |
| `change_pan()` | command | 112 | planned | modes 0/1/2 |  |  |
| `change_tune()` | command | 113 | planned | millicents |  |  |
| `change_velo()` | command | 114 | planned | on note, before first wait |  |  |
| `change_vol()` | command | 115 | planned | millidecibels, modes 0/1/2 |  |  |
| `delete_event_mark()` | command | 116 | proposed | companion of by_marks |  |  |
| `event_status()` | command | 117 | proposed (no spec yet) |  |  |  |
| `fade_in()` | command | 118 | proposed (no spec yet) |  |  |  |
| `fade_out()` | command | 119 | proposed (no spec yet) |  |  |  |
| `get_event_ids()` | command | 120 | proposed (no spec yet) |  |  |  |
| `get_event_mark()` | command | 121 | proposed (no spec yet) |  |  |  |
| `get_event_par()` | command | 122 | planned |  |  |  |
| `get_event_par_arr()` | command | 124 | unsupported |  |  |  |
| `ignore_event()` | command | 126 | planned |  |  |  |
| `redirect_output()` | command | 127 | unsupported |  |  |  |
| `set_event_mark()` | command | 128 | proposed | companion of by_marks |  |  |
| `set_event_par()` | command | 129 | planned |  |  |  |
| `set_event_par_arr()` | command | 131 | unsupported | custom parameters 4-15, allow-group array |  |  |
| `set_map_editor_event_color()` | command | 133 | unsupported |  |  |  |

## Group commands (ch. 13)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `allow_group()` | command | 134 | planned |  |  |  |
| `disallow_group()` | command | 135 | planned |  |  |  |
| `get_group_idx()` | command | 136 | planned | replaces find_group (M3b.md name) |  |  |
| `find_group()` | command (deprecated 7.1) | K6.7 p. 103 | planned (deprecated alias) | returns 0 when not found |  |  |
| `get_purge_state()` | command | 137 | unsupported |  |  |  |
| `group_name()` | command | 138 | proposed (no spec yet) |  |  |  |
| `purge_group()` | command | 139 | unsupported |  |  |  |

## Keyboard commands (ch. 14)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `get_key_color()` | command | 140 | unsupported | keyboard colouring: a later skin track |  |  |
| `get_key_name()` | command | 141 | unsupported | keyboard colouring: a later skin track |  |  |
| `get_key_triggerstate()` | command | 142 | unsupported | keyboard colouring: a later skin track |  |  |
| `get_key_type()` | command | 143 | unsupported | keyboard colouring: a later skin track |  |  |
| `get_keyrange_min_note()` | command | 144 | unsupported | keyboard colouring: a later skin track |  |  |
| `get_keyrange_max_note()` | command | 145 | unsupported | keyboard colouring: a later skin track |  |  |
| `get_keyrange_name()` | command | 146 | unsupported | keyboard colouring: a later skin track |  |  |
| `set_key_color()` | command | 147 | unsupported | keyboard colouring: a later skin track |  |  |
| `set_key_name()` | command | 149 | unsupported | keyboard colouring: a later skin track |  |  |
| `set_key_pressed()` | command | 150 | unsupported | keyboard colouring: a later skin track |  |  |
| `set_key_pressed_support()` | command | 151 | unsupported | keyboard colouring: a later skin track |  |  |
| `set_key_type()` | command | 152 | unsupported | keyboard colouring: a later skin track |  |  |
| `set_keyrange()` | command | 153 | unsupported | keyboard colouring: a later skin track |  |  |
| `remove_keyrange()` | command | 154 | unsupported | keyboard colouring: a later skin track |  |  |

## Load/save commands (ch. 15)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `get_folder()` | command | 156 | unsupported | file access |  |  |
| `load_array()` | command | 158 | unsupported | file access |  |  |
| `load_array_str()` | command | 160 | unsupported | file access |  |  |
| `load_ir_sample()` | command | 162 | unsupported | file access |  |  |
| `save_array()` | command | 164 | unsupported | file access |  |  |
| `save_array_str()` | command | 165 | unsupported | file access |  |  |
| `save_midi_file()` | command | 167 | unsupported | file access |  |  |
| `load_midi_file()` | command | 4 (named in an example only) | unsupported | file access |  |  |

## MIDI object commands (ch. 16)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `by_marks() (MIDI objects)` | command | 170 | unsupported |  |  |  |
| `by_track()` | command | 171 | unsupported |  |  |  |
| `mf_copy_export_area()` | command | 172 | unsupported |  |  |  |
| `mf_get_buffer_size()` | command | 173 | unsupported |  |  |  |
| `mf_get_event_par()` | command | 174 | unsupported |  |  |  |
| `mf_get_first()` | command | 175 | unsupported |  |  |  |
| `mf_get_id()` | command | 176 | unsupported |  |  |  |
| `mf_get_last()` | command | 177 | unsupported |  |  |  |
| `mf_get_last_filename()` | command | 178 | unsupported |  |  |  |
| `mf_get_mark()` | command | 180 | unsupported |  |  |  |
| `mf_get_next()` | command | 181 | unsupported |  |  |  |
| `mf_get_next_at()` | command | 182 | unsupported |  |  |  |
| `mf_get_num_tracks()` | command | 183 | unsupported |  |  |  |
| `mf_get_prev()` | command | 184 | unsupported |  |  |  |
| `mf_get_prev_at()` | command | 185 | unsupported |  |  |  |
| `mf_insert_event()` | command | 186 | unsupported |  |  |  |
| `mf_insert_file()` | command | 187 | unsupported |  |  |  |
| `mf_remove_event()` | command | 189 | unsupported |  |  |  |
| `mf_reset()` | command | 190 | unsupported |  |  |  |
| `mf_set_buffer_size()` | command | 191 | unsupported |  |  |  |
| `mf_set_event_par()` | command | 192 | unsupported |  |  |  |
| `mf_set_export_area()` | command | 193 | unsupported |  |  |  |
| `mf_set_mark()` | command | 195 | unsupported |  |  |  |
| `mf_set_num_export_areas()` | command | 196 | unsupported |  |  |  |
| `mf_get_channel(), mf_get_command(), mf_get_byte_one(), mf_get_byte_two(), mf_get_pos(), mf_get_track_idx(), mf_set_channel(), mf_set_command(), mf_set_byte_one(), mf_set_byte_two(), mf_set_pos() (named in the Kontakt 5 history only)` | command | 392 | unsupported |  |  |  |

## Music information retrieval (ch. 17)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `detect_key()` | command | 198 | unsupported |  |  |  |
| `detect_pitch()` | command | 199 | unsupported |  |  |  |
| `detect_loudness()` | command | 200 | unsupported |  |  |  |
| `detect_peak()` | command | 201 | unsupported |  |  |  |
| `detect_rms()` | command | 202 | unsupported |  |  |  |
| `detect_tempo()` | command | 203 | unsupported |  |  |  |
| `detect_sample_type()` | command | 204 | unsupported |  |  |  |
| `detect_drum_type()` | command | 205 | unsupported |  |  |  |
| `detect_instrument_type()` | command | 206 | unsupported |  |  |  |

## Time-related commands (ch. 18)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `change_listener_par()` | command | 210 | unsupported |  |  |  |
| `ms_to_ticks()` | command | 211 | unsupported |  |  |  |
| `set_listener()` | command | 212 | unsupported |  |  |  |
| `stop_wait()` | command | 213 | proposed |  |  |  |
| `reset_ksp_timer` | command | 214 | proposed | timer counts rendered time |  |  |
| `ticks_to_ms()` | command | 215 | unsupported |  |  |  |
| `wait()` | command | 216 | planned | microseconds -> sample time |  |  |
| `wait_async()` | command | 217 | unsupported |  |  |  |
| `wait_ticks()` | command | 218 | proposed | 960 ticks per quarter |  |  |

## User interface commands (ch. 19)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `add_menu_item()` | command | 219 | proposed | needed by ui_menu; on init only |  |  |
| `add_text_line()` | command | 220 | proposed (no spec yet) |  |  |  |
| `attach_level_meter()` | command | 221 | unsupported |  |  |  |
| `attach_zone()` | command | 223 | unsupported |  |  |  |
| `expose_controls` | command | 224 | unsupported | Komplete UI |  |  |
| `fs_get_filename()` | command | 225 | unsupported |  |  |  |
| `fs_navigate()` | command | 226 | unsupported |  |  |  |
| `get_control_par()` | command | 227 | proposed |  |  |  |
| `get_control_par_str()` | command | 227 | proposed |  |  |  |
| `get_control_par_arr()` | command | 228 | unsupported |  |  |  |
| `get_control_par_real_arr()` | command | 368 | unsupported | XY pad |  |  |
| `get_font_id()` | command | 230 | unsupported |  |  |  |
| `get_menu_item_str()` | command | 231 | proposed (no spec yet) |  |  |  |
| `get_menu_item_value()` | command | 232 | proposed (no spec yet) |  |  |  |
| `get_menu_item_visibility()` | command | 233 | unsupported |  |  |  |
| `get_ui_id()` | command | 234 | proposed | needed by set_control_par |  |  |
| `get_ui_wf_property()` | command | 235 | unsupported |  |  |  |
| `hide_part()` | command | 236 | unsupported |  |  |  |
| `load_komplete_ui()` | command | 237 | unsupported |  |  |  |
| `load_performance_view()` | command | 238 | unsupported |  |  |  |
| `make_perfview` | command | 239 | unsupported |  |  |  |
| `move_control()` | command | 240 | unsupported |  |  |  |
| `move_control_px()` | command | 241 | unsupported |  |  |  |
| `set_control_help()` | command | 242 | unsupported |  |  |  |
| `set_control_par()` | command | 243 | planned | the parameters of Part 4.3 |  |  |
| `set_control_par_str()` | command | 243 | proposed |  |  |  |
| `set_control_par_arr()` | command | 244 | unsupported |  |  |  |
| `set_control_par_str_arr()` | command | 294 | unsupported |  |  |  |
| `set_control_par_real_arr()` | command | 368 | unsupported | XY pad |  |  |
| `set_knob_defval()` | command | 245 | proposed |  |  |  |
| `set_knob_label()` | command | 246 | proposed |  |  |  |
| `set_knob_unit()` | command | 247 | proposed |  |  |  |
| `set_menu_item_str()` | command | 248 | proposed (no spec yet) |  |  |  |
| `set_menu_item_value()` | command | 249 | proposed (no spec yet) |  |  |  |
| `set_menu_item_visibility()` | command | 250 | unsupported |  |  |  |
| `set_table_steps_shown()` | command | 251 | unsupported |  |  |  |
| `set_script_title()` | command | 252 | unsupported |  |  |  |
| `set_skin_offset()` | command | 253 | unsupported |  |  |  |
| `set_text()` | command | 254 | proposed |  |  |  |
| `set_ui_color()` | command | 255 | unsupported |  |  |  |
| `set_ui_height()` | command | 256 | unsupported |  |  |  |
| `set_ui_height_px()` | command | 257 | unsupported |  |  |  |
| `set_ui_width_px()` | command | 258 | unsupported |  |  |  |
| `set_ui_wf_property()` | command | 259 | unsupported |  |  |  |

## Zone commands (ch. 20)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `find_zone()` | command | 261 | unsupported |  |  |  |
| `get_sample_length()` | command | 261 | unsupported |  |  |  |
| `num_slices_zone()` | command | 261 | unsupported |  |  |  |
| `zone_slice_length()` | command | 261 | unsupported |  |  |  |
| `zone_slice_start()` | command | 261 | unsupported |  |  |  |
| `zone_slice_idx_loop_start()` | command | 261 | unsupported |  |  |  |
| `zone_slice_idx_loop_end()` | command | 261 | unsupported |  |  |  |
| `zone_slice_loop_count()` | command | 261 | unsupported |  |  |  |
| `dont_use_machine_mode()` | command | 261 | unsupported |  |  |  |
| `get_loop_par()` | command | 262 | unsupported |  |  |  |
| `get_num_zones()` | command | 263 | unsupported |  |  |  |
| `get_sample()` | command | 264 | unsupported |  |  |  |
| `get_sel_zones_idx()` | command | 265 | unsupported |  |  |  |
| `get_zone_id()` | command | 267 | unsupported |  |  |  |
| `get_zone_par()` | command | 268 | unsupported |  |  |  |
| `get_zone_status()` | command | 269 | unsupported |  |  |  |
| `set_loop_par()` | command | 270 | unsupported |  |  |  |
| `set_num_user_zones()` | command | 271 | unsupported |  |  |  |
| `set_sample()` | command | 272 | unsupported |  |  |  |
| `set_zone_par()` | command | 273 | unsupported |  |  |  |
| `is_zone_empty() (deprecated 7.1)` | command | 368 | unsupported |  |  |  |

## Built-in variables and constants (ch. 21)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$EVENT_ID` | variable | 277 | planned |  |  |  |
| `$EVENT_NOTE` | variable | 277 | planned |  |  |  |
| `$EVENT_VELOCITY` | variable | 277 | planned |  |  |  |
| `$ALL_EVENTS` | constant | 277 | planned |  |  |  |
| `$ALL_GROUPS` | constant | 277 | planned |  |  |  |
| `$MARK_1 ... $MARK_28` | constant | 277 | planned |  |  |  |
| `%CC[]` | variable | 277 | planned |  |  |  |
| `$CC_NUM` | variable | 277 | planned |  |  |  |
| `%CC_TOUCHED[]` | variable | 277 | proposed |  |  |  |
| `$VCC_PITCH_BEND, $VCC_MONO_AT` | constant | 279 | planned |  |  |  |
| `$VNC_PITCH_BEND` | constant | 279 | unsupported |  |  |  |
| `$EVENT_PAR_0 ... $EVENT_PAR_3` | constant | 278 | planned |  |  |  |
| `$EVENT_PAR_VOLUME, _PAN, _TUNE, _NOTE, _VELOCITY` | constant | 278 | planned |  |  |  |
| `$EVENT_PAR_REL_VELOCITY, _MIDI_CHANNEL` | constant | 278 | planned |  |  |  |
| `$EVENT_PAR_SOURCE, _PLAY_POS, _ZONE_ID` | constant | 278 | planned | read-only |  |  |
| `$EVENT_PAR_ALLOW_GROUP, _CUSTOM, _MOD_VALUE_ID, _MOD_VALUE_EX_ID` | constant | 278 | unsupported | array forms |  |  |
| `$EVENT_PAR_MIDI_COMMAND, _MIDI_BYTE_1, _MIDI_BYTE_2` | constant | 278 | unsupported | multi script |  |  |
| `$EVENT_PAR_POS, _NOTE_LENGTH, _ID, _TRACK_NR` | constant | 278 | unsupported | MIDI objects |  |  |
| `%EVENT_PAR[]` | variable | 278 | proposed |  |  |  |
| `$EVENT_STATUS_INACTIVE, $EVENT_STATUS_NOTE_QUEUE` | constant | 278 | proposed (no spec yet) |  |  |  |
| `$EVENT_STATUS_MIDI_QUEUE` | constant | 278 | unsupported | multi script |  |  |
| `%GROUPS_AFFECTED[]` | variable | 279 | unsupported |  |  |  |
| `$NOTE_HELD` | variable | 279 | proposed |  |  |  |
| `%KEY_DOWN[]` | variable | 279 | proposed |  |  |  |
| `%KEY_DOWN_OCT[]` | variable | 280 | proposed (no spec yet) |  |  |  |
| `%POLY_AT[], $POLY_AT_NUM` | variable | 279 | unsupported |  |  |  |
| `$RPN_ADDRESS, $RPN_VALUE` | variable | 279 | unsupported |  |  |  |
| `$CURRENT_EVENT` | variable | 277 | unsupported | MIDI objects |  |  |
| `$CURRENT_SCRIPT_SLOT` | variable | 275 | proposed | always 0 |  |  |
| `%GROUPS_SELECTED[], $REF_GROUP_IDX` | variable | 275-276 | unsupported | edit view |  |  |
| `$NI_ASYNC_EXIT_STATUS, $NI_ASYNC_ID` | variable | 275 | unsupported |  |  |  |
| `$NI_BUS_OFFSET` | constant | 275 | unsupported | buses |  |  |
| `$NUM_GROUPS` | variable | 275 | proposed |  |  |  |
| `$NUM_ZONES` | variable | 275 | proposed (no spec yet) |  |  |  |
| `$NUM_OUTPUT_CHANNELS` | variable | 275 | unsupported |  |  |  |
| `$PLAYED_VOICES_INST, $PLAYED_VOICES_TOTAL` | variable | 275 | proposed (no spec yet) |  |  |  |
| `$GET_FOLDER_* path constants` | constant | 276 | unsupported | file access |  |  |
| `$NI_VL_TMPRO_*` | constant | 276 | unsupported |  |  |  |
| `$NI_DATE_*, $NI_TIME_*` | variable | 281 | unsupported | wall clock (non-deterministic) |  |  |
| `$DISTANCE_BAR_START` | variable | 281 | proposed (no spec yet) |  |  |  |
| `$DURATION_BAR` | variable | 281 | proposed |  |  |  |
| `$DURATION_QUARTER and the other $DURATION_*` | variable | 281 | proposed |  |  |  |
| `$ENGINE_UPTIME` | variable | 281 | proposed | rendered time |  |  |
| `$KSP_TIMER` | variable | 282 | proposed | deviation: rendered time, not CPU clock (Part 7) |  |  |
| `$NI_SONG_POSITION` | variable | 282 | proposed (no spec yet) |  |  |  |
| `$NI_TRANSPORT_RUNNING` | variable | 282 | proposed (no spec yet) |  |  |  |
| `$SIGNATURE_NUM, $SIGNATURE_DENOM` | variable | 282 | proposed (no spec yet) |  |  |  |
| `$NI_SYNC_UNIT_*` | constant | 282 | unsupported | tempo-synced engine parameters |  |  |
| `%NOTE_DURATION[]` | variable | 283 | proposed |  |  |  |
| `$NI_BAR_START_POSITION` | variable | 283 | proposed (no spec yet) |  |  |  |
| `$NI_CALLBACK_ID` | variable | 284 | proposed |  |  |  |
| `$NI_CALLBACK_TYPE and $NI_CB_TYPE_*` | variable | 284 | proposed |  |  |  |
| `$KNOB_UNIT_*` | constant | 284 | proposed |  |  |  |
| `$NI_UI_ID` | variable | 284 | proposed |  |  |  |
| `$NI_SIGNAL_*` | constant | 285 | unsupported | listener |  |  |
| `$NI_KONTAKT_IS_HEADLESS` | variable | 285 | proposed (no spec yet) | 0 |  |  |
| `$NI_KONTAKT_IS_STANDALONE` | variable | 285 | proposed (no spec yet) | 0 |  |  |
| `$NI_NOT_FOUND` | constant | 136 | planned |  |  |  |

## Control parameters (ch. 22)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$CONTROL_PAR_VALUE` | control parameter | 291 | planned |  |  |  |
| `$CONTROL_PAR_DEFAULT_VALUE` | control parameter | 291 | planned |  |  |  |
| `$CONTROL_PAR_MIN_VALUE, _MAX_VALUE` | control parameter | 291 | planned | get only |  |  |
| `$CONTROL_PAR_LABEL` | control parameter | 292 | planned |  |  |  |
| `$CONTROL_PAR_TEXT` | control parameter | 292 | planned |  |  |  |
| `$CONTROL_PAR_UNIT` | control parameter | 292 | planned |  |  |  |
| `$CONTROL_PAR_HELP` | control parameter | 292 | planned |  |  |  |
| `$CONTROL_PAR_SHORT_NAME` | control parameter | 292 | planned |  |  |  |
| `$CONTROL_PAR_IDENTIFIER` | control parameter | 292 | planned | get_control_par_str only |  |  |
| `$CONTROL_PAR_AUTOMATION_NAME` | control parameter | 294 | planned |  |  |  |
| `$CONTROL_PAR_ALLOW_AUTOMATION` | control parameter | 294 | planned | on init only |  |  |
| `$CONTROL_PAR_AUTOMATION_ID` | control parameter | 294 | planned | on init only |  |  |
| `$CONTROL_PAR_CUSTOM_ID` | control parameter | 287 | planned |  |  |  |
| `$CONTROL_PAR_TYPE` | control parameter | 287 | planned | get only |  |  |
| `$CONTROL_PAR_HIDE and $HIDE_*` | control parameter | 288 | planned |  |  |  |
| `$CONTROL_PAR_POS_X/_Y, _WIDTH, _HEIGHT, _GRID_*` | control parameter | 288 | planned | skin hints |  |  |
| `$CONTROL_PAR_NUM_ITEMS, _SELECTED_ITEM_IDX` | control parameter | 298 | planned | menu, get only |  |  |
| `$CONTROL_PAR_NONE` | control parameter | 287 | planned | no effect |  |  |
| `all other $CONTROL_PAR_* (pictures, fonts, colours, Z layer, key modifiers, mouse behaviour, per-widget parameters of unsupported widgets)` | control parameter | 289-302 | unsupported | logged, ignored |  |  |
| `$INST_ICON_ID, $INST_WALLPAPER_ID` | constant | 296 | unsupported |  |  |  |

## Engine parameters (ch. 23)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$ENGINE_PAR_VOLUME` | engine parameter | 305 | planned |  |  |  |
| `$ENGINE_PAR_PAN` | engine parameter | 305 | planned |  |  |  |
| `$ENGINE_PAR_TUNE` | engine parameter | 305 | planned |  |  |  |
| `$ENGINE_PAR_CUTOFF` | engine parameter | 309 | planned |  |  |  |
| `$ENGINE_PAR_RESONANCE` | engine parameter | 309 | planned |  |  |  |
| `$ENGINE_PAR_ATTACK` | engine parameter | 332 | planned | AHDSR |  |  |
| `$ENGINE_PAR_RELEASE` | engine parameter | 332 | planned | AHDSR |  |  |
| `other instrument/amplifier parameters (phase invert, LR swap, post-FX slot, output channel, voice group)` | engine parameter | 305 | unsupported |  |  |  |
| `Source-module parameters (modes, HQI, Time Machine, Wavetable, S1200)` | engine parameter | 306-308 | unsupported |  |  |  |
| `other filter and EQ parameters` | engine parameter | 309-310 | unsupported |  |  |  |
| `insert effects (dynamics, amps, stomps, lo-fi, tape, modulation, mangling, spatial, utilities)` | engine parameter | 311-326 | unsupported |  |  |  |
| `send effects (delay, reverb, modulation, utilities)` | engine parameter | 327-331 | unsupported |  |  |  |
| `modulation parameters other than AHDSR attack/release (intensity, bypass, retrigger, DBD, Flex, envelope follower, LFO, step, glide, *_UNIT)` | engine parameter | 332-334 | unsupported |  |  |  |
| `module types and subtypes, group start options` | engine parameter | 335-339 | unsupported |  |  |  |

## Zone parameters (ch. 24)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `$ZONE_PAR_*, $LOOP_PAR_*, sample parameters` | zone parameter | 340-344 | unsupported |  |  |  |

## Multi script (ch. 25)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `multi scripts as a whole` | script kind | 345 | unsupported | refused with one log line |  |  |
| `ignore_midi` | command | 346 | unsupported |  |  |  |
| `set_midi()` | command | 348 | unsupported |  |  |  |
| `$MIDI_CHANNEL, $MIDI_COMMAND, $MIDI_BYTE_1, $MIDI_BYTE_2, $MIDI_COMMAND_*` | variable | 349 | unsupported |  |  |  |

## Advanced concepts (ch. 26)

| Name | Kind | [K8] page | M3b status | Notes | T5 result | Test |
|---|---|---|---|---|---|---|
| `SET_CONDITION()` | preprocessor | 353 | proposed | text pass, one slot (ksp.md Part 6); approximated |  |  |
| `RESET_CONDITION()` | preprocessor | 353 | proposed | text pass, one slot (ksp.md Part 6); approximated |  |  |
| `USE_CODE_IF() ... END_USE_CODE` | preprocessor | 353 | proposed | text pass, one slot (ksp.md Part 6); approximated |  |  |
| `USE_CODE_IF_NOT() ... END_USE_CODE` | preprocessor | 353 | proposed | text pass, one slot (ksp.md Part 6); approximated |  |  |
| `NO_SYS_SCRIPT_GROUP_START, _PEDAL, _RLS_TRIG` | preprocessor symbol | 353 | unsupported |  |  |  |
| `reset_rls_trig_counter()` | command | 353 | unsupported |  |  |  |
| `will_never_terminate()` | command | 353 | unsupported |  |  |  |
| `pgs_create_key()` | command | 355 | unsupported |  |  |  |
| `pgs_key_exists()` | command | 355 | unsupported |  |  |  |
| `pgs_set_key_val()` | command | 355 | unsupported |  |  |  |
| `pgs_get_key_val()` | command | 355 | unsupported |  |  |  |
| `pgs_create_str_key()` | command | 356 | unsupported |  |  |  |
| `pgs_str_key_exists()` | command | 356 | unsupported |  |  |  |
| `pgs_set_str_key_val()` | command | 356 | unsupported |  |  |  |
| `pgs_get_str_key_val()` | command | 356 | unsupported |  |  |  |
| `Changing FX from KSP` | concept | 351 | unsupported | effect types |  |  |
| `Resource Container` | concept | 359 | unsupported |  |  |  |

---

Row count: 390 (90 planned, 72 proposed, 199 unsupported, 3 planned (deprecated alias), 26 proposed (no spec yet)).
