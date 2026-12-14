-- Humanize (a Beast Sampler example script, M3b/T3).
-- Each note starts up to LATE milliseconds late and its velocity moves by up to SPREAD,
-- from the instrument's seeded random stream: the same project renders the same way every
-- time, live or offline.
local LATE = 12
local SPREAD = 0.15

local played = {} -- the incoming note id -> the note we played (or "released")

function on_note(e)
  ignore_event()
  local delay = math.random(0, ms(LATE))
  local velocity = math.clamp(e.velocity + SPREAD * (2 * math.random() - 1), 0.05, 1)
  if delay > 0 then
    wait(delay)
  end
  if played[e.id] == "released" then
    -- the key came up while we waited: still play it, briefly
    played[e.id] = nil
    play_note(e.key, velocity, ms(30))
    return
  end
  played[e.id] = play_note(e.key, velocity)
end

function on_release(e)
  local id = played[e.id]
  if id == nil then
    played[e.id] = "released"
  elseif id ~= "released" then
    played[e.id] = nil
    release_note(id)
  end
end
