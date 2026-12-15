-- Legato, humanize and harmony (a Beast Sampler example script, M3b/T6).
-- One line at a time: a key played over a held key takes over from it and glides from its
-- pitch. Every note starts a little late and its velocity moves a little, from the seeded
-- random stream (the same project renders the same way every time). Every note also plays a
-- diatonic third above it in C major, softer, gliding with it.
local GLIDE = 80 -- ms
local STEPS = 8
local LATE = 8 -- ms, at most
local SPREAD = 0.1 -- velocity, either way
local HARMONY = 2 -- scale steps above: 2 is a third, 4 a fifth
local SOFTER = 0.6 -- the harmony's velocity, relative

local SCALE = { 0, 2, 4, 5, 7, 9, 11 } -- C major

-- the key HARMONY scale steps above `key` (a key outside the scale gets a minor third)
local function harmony(key)
  local pc = key % 12
  for i, s in ipairs(SCALE) do
    if s == pc then
      local j = i - 1 + HARMONY
      local up = SCALE[j % 7 + 1] + 12 * (j // 7)
      return key - pc + up
    end
  end
  return key + 3
end

local playing = nil -- { id = our note, from = the key's event, key = key }
local waiting = {} -- the key's event -> true while its start waits, "released" if it came up

function on_init()
  log("legato harmony: glide", GLIDE, "ms, harmony", HARMONY, "scale steps up")
end

function on_note(e)
  ignore_event() -- we play the notes ourselves
  waiting[e.id] = true
  local delay = math.random(0, ms(LATE))
  local velocity = math.clamp(e.velocity + SPREAD * (2 * math.random() - 1), 0.05, 1)
  if delay > 0 then
    wait(delay)
  end
  local up_early = waiting[e.id] == "released"
  waiting[e.id] = nil
  if up_early then
    return -- the key came up before its note started
  end
  local before = playing
  local id = play_note(e.key, velocity)
  local up = harmony(e.key)
  local h = nil
  if up <= 127 then
    h = play_note(up, velocity * SOFTER, nil, id) -- released with its note
  end
  playing = { id = id, from = e.id, key = e.key }
  if before == nil then
    return
  end
  release_note(before.id) -- legato: the held note hands over
  local offset = before.key - e.key
  change_tune(id, offset)
  if h then
    change_tune(h, offset)
  end
  for i = 1, STEPS do
    wait(ms(GLIDE / STEPS))
    if playing == nil or playing.id ~= id then
      return -- another key took over
    end
    change_tune(id, offset * (1 - i / STEPS))
    if h then
      change_tune(h, offset * (1 - i / STEPS))
    end
  end
end

function on_release(e)
  if waiting[e.id] then
    waiting[e.id] = "released"
  elseif playing ~= nil and playing.from == e.id then
    release_note(playing.id)
    playing = nil
  end
end
