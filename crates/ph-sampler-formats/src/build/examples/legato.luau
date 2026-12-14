-- Legato with glide (a Beast Sampler example script, M3b/T3).
-- One note at a time. A key played while another is held does not start fresh: the
-- sounding note hands over to the new key, which starts at the old pitch and glides to its
-- own over GLIDE milliseconds, a little softer than a fresh attack.
local GLIDE = 80
local STEPS = 16
local SOFTER = -3 -- dB on a legato transition

local playing = nil -- the note we play: { id = our note, from = the key's event, key = key }

function on_init()
  log("legato with glide:", GLIDE, "ms")
end

function on_note(e)
  ignore_event() -- we play the note ourselves
  local before = playing
  local id = play_note(e.key, e.velocity)
  playing = { id = id, from = e.id, key = e.key }
  if before == nil then
    return
  end
  release_note(before.id)
  local offset = before.key - e.key
  change_volume(id, SOFTER)
  change_tune(id, offset)
  for i = 1, STEPS do
    wait(ms(GLIDE / STEPS))
    if playing == nil or playing.id ~= id then
      return -- another key took over
    end
    change_tune(id, offset * (1 - i / STEPS))
  end
end

function on_release(e)
  if playing ~= nil and playing.from == e.id then
    release_note(playing.id)
    playing = nil
  end
end
