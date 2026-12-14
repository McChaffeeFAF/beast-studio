-- Strum (a Beast Sampler example script, M3b/T3).
-- Every key plays a major chord: the root, then the third, fifth and octave above it, one
-- string every STRUM frames (sample frames), so the chord rolls upwards like a strummed
-- guitar. The added notes follow the key: releasing it releases the chord.
local STRUM = ms(15)
local CHORD = { 4, 7, 12 }

function on_init()
  log("strum: one string every", STRUM, "frames")
end

function on_note(e)
  for _, step in ipairs(CHORD) do
    wait(STRUM)
    if e.key + step <= 127 then
      play_note(e.key + step, e.velocity, nil, e.id)
    end
  end
end
