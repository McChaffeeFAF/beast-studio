# Beast Sampler Luau scripts: the API (M3b/T3)

A Beast Sampler instrument can carry a **Luau** script (`[script]` in `instrument.toml`,
`scripts/main.luau`; set by agents with `sampler.script_set`). The script hears the notes,
controllers and controls the instrument gets, and answers with notes and changes. This page
is the reference for script authors. How the host runs scripts (time, determinism, budget,
sandbox) is the contract in [`script-host.md`](script-host.md); this page only repeats what
an author needs.

- Luau **0.748** (mlua 0.12.3, `luau0-src` 0.24.1), compiler optimisation level **1**,
  debug level 1. The version and level are pinned: they decide the budget counts.
- Scripts are text. Bytecode is refused.
- One script instance per channel that plays the instrument. Instances share nothing.
- **Time is sample frames** since the instance's last reset (play start, stop, seek, an edit
  to the instrument). `ms(x)` converts milliseconds to frames.

**Where scripts are written.** People edit them in the instrument window's **Script** tab
(M3b/T6): Luau and KSP are highlighted, lines are numbered, an error from the log is marked
on its line (the message shows on hover) and the log runs beside the editor. **Apply**
(Ctrl+Enter in the editor) sends `sampler.script_set` as the person: one undo step in
History, like an agent's. The script restarts (a new instance at time 0) and playback keeps
going. Edits not yet applied are kept per instrument while its window is open and never
change the project; text undo inside the editor is the editor's own. Agents do the same with
`sampler.script_set` and read the log, and `errors` with their lines, with
`sampler.script_log`.

## 1. A first script

```lua
-- every note also plays an octave up, a little softer
function on_note(e)
  play_note(math.min(e.key + 12, 127), e.velocity * 0.6, nil, e.id)
end
```

The added note is a **child** of the incoming one (`e.id`): it is released when the key is.

## 2. Callbacks

Define any of these as globals. A callback that is missing is skipped.

| Callback | Called | Arguments |
|---|---|---|
| `on_init()` | when the instance starts, before any event: at every play start, stop and seek (see below) | – |
| `on_note(e)` | a note-on | `e.id`, `e.key` 0..127, `e.velocity` 0..1, `e.pan` −1..1, `e.tune` semitones |
| `on_release(e)` | a note-off | `e.id`, `e.key`, `e.velocity` 0..1 |
| `on_controller(c, v)` | a MIDI controller or pitch bend | `c` 0..127 (CC), 128 pitch bend; `v` 0..1 (bend −1..1) |
| `on_control(id, v)` | an instrument control moved (its parameter, automation or learned CC) | the control id, the value in the control's range |
| `on_timer(token)` | a timer set with `set_timer` came due | the token |

The script's top level runs before `on_init` (define functions and tables there).

**The script starts afresh at every reset** (play start, stop, seek, an edit to the
instrument): its variables are gone, the top level and `on_init` run again, and what it
changed in the sampler (group and zone offsets, controls it moved) is undone. So a script
cannot carry anything from one play to the next, and a play sounds exactly like an offline
render of the same song.

**Controller lanes** (a pattern's CC or pitch-bend lane) reach `on_controller` ahead of the
audio like notes do, so a script that plays from them renders the same live and offline.
A **live** controller (a hardware knob) and **control moves** reach the script one block
late, on the live path (see [`script-host.md`](script-host.md) §1).

## 3. Functions

### Notes

| Function | Does | Returns |
|---|---|---|
| `play_note(key, velocity, duration?, parent?)` | starts a note now. `duration` (frames) releases it by itself; without one it plays until `release_note`, or until `parent` is released when it has a parent. A child of a note that is not sounding does not start. | the new note's id |
| `release_note(id)` | releases a note the script started (and its children) | – |
| `ignore_event()` | the incoming note (in `on_note`) or release (in `on_release`) does not play; the release of an ignored note is ignored too | – |
| `event_id()` | the id of the event the callback is handling (nil in `on_init` and `on_timer`) | id or nil |

### Changing notes

`id` is the incoming note (`e.id`) or a note the script started. `relative` (default false)
adds to the current value instead of setting it.

| Function | Units |
|---|---|
| `change_tune(id, semitones, relative?)` | semitones (fractions allowed) |
| `change_volume(id, db, relative?)` | dB |
| `change_pan(id, pan, relative?)` | −1 (left) .. 1 (right) |

Changing the incoming note inside its own `on_note` changes how it starts. Later changes
(after `wait`, from a timer) apply from the next control period of the sound (32 frames).

### The instrument

| Function | Does |
|---|---|
| `set_group_param(group, name, value)` | a group's `gain` (linear factor), `volume` (dB), `pan` (−1..1) or `tune` (semitones), as an offset over the instrument's own setting. `group` is the model's group id. |
| `set_zone_param(zone, name, value)` | the same for one zone |
| `set_control(id, value)` | moves an instrument control (its bindings follow). The script is not told about its own move. |

A group also takes `cutoff` (Hz, 10..22000) and `resonance` (dB, 0..40), which replace its
filter's values (over the saved ones and any control binding) and follow sounding notes, and
`attack` and `release` (seconds, 0..60), which replace its amplitude envelope's stages for
notes that start afterwards. On a group without a filter the filter names do nothing; on a
zone none of the four does anything (zones have no filter or envelope of their own).

### Time

| Function | Returns |
|---|---|
| `now()` | the current time in frames |
| `sample_rate()` | frames per second |
| `ms(x)` | `x` milliseconds in frames (rounded) |
| `wait(frames)` | pauses the callback for `frames` (at least 1); the rest of it runs later, at that time. Only in a callback, not inside a coroutine the script made. |
| `set_timer(frames, token)` | calls `on_timer(token)` after `frames` (at least 1); `token` is a whole number ≥ 0 |

### Randomness and logging

- `math.random()`, `math.random(n)`, `math.random(m, n)`: as in Lua, but drawn from the
  instance's **seeded** stream: the same project plays the same numbers every time, live
  or offline, and the stream restarts at every reset. `math.randomseed` is not available.
- `log(...)`: one line in the script log (`sampler.script_log`, the instrument window's
  Script tab), its values separated by spaces, with the script line it came from. Values
  are shown without memory addresses (`table`, `function`), so a log is the same every run.

## 4. What a script cannot do

There is no `require`, `os`, `io`, `debug`, `loadstring`, `collectgarbage`, `getfenv`,
`setfenv`, `gcinfo` or `print`; no file, network, process or clock access. The full list of
globals a script sees is pinned by the `ph-script` test `the_global_names_are_pinned`.

- **Budget:** each callback (and each part of it after a `wait`) may spend **1 000 000
  interrupt points** (calls, returns, loop back-edges). A callback that runs past it is
  stopped, and **everything it did is dropped**: the note plays as if unscripted. `pcall`
  cannot catch it.
- **Memory:** an instance may hold **16 MiB**. Going over stops the script for good; the
  instrument plays unscripted and the log says so.
- **Errors:** a syntax error or a runtime error never stops playback. A runtime error in a
  callback drops what that callback did; an error while loading (or in `on_init`) stops
  the script and the instrument plays unscripted. Either way the error and its line go to
  the log.
- `pairs` visits string and number keys in a stable order; sort other keys yourself.

## 5. Examples

Four example instruments ship with their scripts (generated folders:
`ph_sampler_formats::build::examples`; scripts in
`crates/ph-sampler-formats/src/build/examples/`): **legato with glide**, **humanize**,
**strum**, and **legato harmony** (M3b/T6: legato with glide, seeded humanize and a diatonic
third above every note in C major; the script of M3b acceptance criterion 1). Shorter ones:

### Humanize: seeded timing and velocity

```lua
local played = {}
function on_note(e)
  ignore_event()
  wait(math.random(1, ms(10)))                 -- up to 10 ms late
  local v = math.clamp(e.velocity + 0.2 * (math.random() - 0.5), 0.05, 1)
  played[e.id] = play_note(e.key, v)
end
function on_release(e)
  if played[e.id] then release_note(played[e.id]) played[e.id] = nil end
end
```

(The shipped example also handles a key released before its delayed start.)

### A strummed chord

```lua
function on_note(e)
  for _, step in ipairs({ 4, 7, 12 }) do
    wait(ms(15))
    play_note(e.key + step, e.velocity, nil, e.id)
  end
end
```

### A glide with timers

```lua
function on_note(e)
  change_tune(e.id, -2)                         -- start two semitones low
  for i = 1, 10 do
    wait(ms(5))
    change_tune(e.id, 0.2, true)                -- and slide up
  end
end
```

### The mod wheel shapes the sound

```lua
local wheel = 0
function on_controller(c, v)
  if c == 1 then wheel = v end
end
function on_note(e)
  change_volume(e.id, -12 * (1 - wheel))        -- softer with the wheel down
end
```

### A control that switches a layer

```lua
-- control 0 ("Layer") on/off: a second group joins in
function on_control(id, v)
  if id == 0 then set_group_param(1, "gain", v > 0.5 and 1 or 0) end
end
function on_init()
  set_group_param(1, "gain", 0)
end
```

### Echoes from a timer

```lua
local echo = {}
function on_note(e)
  echo[#echo + 1] = { key = e.key, velocity = e.velocity * 0.5 }
  set_timer(ms(120), #echo)
end
function on_timer(i)
  local n = echo[i]
  play_note(n.key, n.velocity, ms(80))
end
```
