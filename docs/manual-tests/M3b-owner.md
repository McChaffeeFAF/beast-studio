# M3b manual test: controls, scripts and skins by hand (criterion 9)

For the owner, with the app running on your own audio device and MIDI keyboard. You need one of
your own Pianobook DecentSampler libraries (`.dspreset` or `.dsbundle`) whose player panel has
knobs, ideally with its own background and knob images. The headless parts of all of this are
covered by tests (the acceptance evidence in [`docs/milestones/M3b.md`](../milestones/M3b.md));
this checklist is about how it looks, sounds and feels.

## 1. A DecentSampler library and its panel

1. **Import it.** Drag the `.dspreset` (or `.dsbundle`) from Explorer onto the **channel rack**.
   The sampler window opens on its **Instrument** tab, showing the library's panel drawn from
   its own images (its background, knobs, buttons and the keyboard colours).
   - **What to expect:** the panel looks close to DecentSampler's, not identical. Text uses
     the app's font; images are stretched to their boxes; a knob without a custom image strip
     is drawn as the app's own knob. Elements the skin does not draw yet (`rectangle`, `line`,
     `xyPad`, `oscilloscope`, `drawbars`, cover art) are left out, and **images that are not
     PNG** (JPEG, for example) are not drawn: the widget falls back to the app's own knob,
     slider or button. Each of these is listed in the **Import report** tab (`ui:skin:...`).
2. **Read the report.** Open **Import report**: the `ui:` lines say which panel elements and
   bindings were approximated or skipped. Check nothing you rely on is skipped.
3. **Use the panel.** Turn each knob with the mouse and play from your keyboard: the sound
   follows (volume, tone, envelope, effect amounts, whatever the library binds). A menu picks
   an entry; a button toggles. Ctrl+Z undoes a whole knob drag in one step.
4. **The generic panel.** Tick **Show generic panel** above the panel: the same controls appear
   as the app's own knobs, sliders, menus and buttons, with their names and values. Move one
   there and untick: the skinned panel shows the new value. An instrument with no panel at all
   (an SFZ, say) always shows the generic panel.
5. **A learned CC.** If the library binds a MIDI CC to a knob (its `<midi>` section), move that
   controller on your keyboard: the knob on the panel moves with it.

## 2. Automate a control

1. Right-click a knob (on the skin or the generic panel) and choose **Create automation clip**.
   A clip appears in the playlist for that control.
2. Draw a ramp in it over a few bars, put a pattern with some notes on the same channel, and
   play the song: the knob moves on the panel as the automation plays, and you hear it.
3. If the control has a learned CC, its right-click menu also has **Show controller lane**,
   which opens the piano roll on that lane: drawing there moves the control too.
4. Export the song (**File > Export audio**) and listen: the export sounds like the playback.

## 3. A scripted instrument, played live

1. Open the sampler window's **Script** tab on the library from section 1 and choose
   **New Luau script**. Replace the text with this harmony script and press **Apply** (or
   Ctrl+Enter):

   ```lua
   function on_note(e)
     play_note(math.min(e.key + 7, 127), e.velocity * 0.6, nil, e.id)
   end
   ```

   The script restarts and playback keeps going. Play a note on your keyboard: you hear it
   plus a fifth above. (The full API is [`docs/formats/luau-api.md`](../formats/luau-api.md).)
2. **The latency readout.** Next to the instrument the window says, for example,
   "+5.3 ms live, scripted" (one audio block at your buffer size). Play fast repeated notes:
   the scripted channel should feel like any other at that buffer size. The figure is one
   audio buffer: about 2.7 ms at 128 samples and 5.3 ms at 256, at 48 kHz; check it matches
   your device's buffer. Sequenced notes from the song are not delayed, and a channel without
   a script shows no readout.
3. **An error on its line.** Type a mistake on line 2 (delete the closing `)`), press **Apply**:
   the editor marks line 2 and the log says what is wrong; the instrument plays unscripted
   meanwhile. Fix it and apply again.
4. **Undo.** Each apply is one step: **Ctrl+Z** (or the History panel, where it is listed like
   an agent's `sampler.script_set`) brings the earlier script back.
5. **Save and reopen.** Save the project, close Beast Studio, start it and open the project:
   the script, the control values and the panel are as you left them.

## 4. Optional: a Kontakt library through your private importer

Only if your importer (outside this repository, installed through the importer hook,
[`docs/formats/importer-hook.md`](../formats/importer-hook.md)) is set up.

1. Drop one of its instruments on the channel rack. Open **Import report** and the **Script**
   tab.
2. **What to expect:** a script in the supported KSP subset runs: play the instrument and
   check what the script does (keyswitches, legato, round robins, its knobs). Every KSP line
   the layer does not support is reported **with its line number** in the script log, never
   silently ignored; the rest of the script still runs. Its `ui_*` widgets appear as the
   instrument's controls (generic panel, or a generated layout if the script positions them).
   The subset and every built-in are listed in [`docs/parity/ksp.md`](../parity/ksp.md).
3. A protected or encrypted script is reported plainly ("this script is protected; it does
   not run") and the instrument plays unscripted. It is never unlocked.

Report anything that looks or sounds different from the library's own player, with the
Import report's contents and, for scripts, the script log, so the parity tables
([`haus-sampler.md`](../parity/haus-sampler.md), [`ksp.md`](../parity/ksp.md)) can be updated.
