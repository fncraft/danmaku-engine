-- Press R to reload the entire project.
require("setup")

local pilot = { portrait = "pip.png", side = "left", speed = 30 }
local keeper = { portrait = "lux.png", side = "right", speed = 24 }

dialogue("intro", function()
    say("Pip", "Tower, I have a light on the runway.", pilot)
    say("Lux", "Just one? Give me a second.", keeper)
end)

stage("Night Shift", function()
    dialogue("intro")

    -- Uncomment to play your own 48 kHz WAV file beside this script.
    -- music("runway.wav")
    for i = 1, 4 do
        wave("lantern", { x = 120 * i + 60, y = -20, to_y = 150,
            travel = 80, hold = 140 })
        wait(0.35)
    end
    wait_clear()
    say("Pip", "That's plenty. You can stop now.", pilot)
    say("Lux", "But you haven't seen the landing lights!", keeper)
    boss {
        name = "Lux",
        phases = {
            { pattern = "pinwheel", health = 450, seconds = 18, sway = 80 },
            { name = "Landing Lights", pattern = "echo", health = 500, seconds = 20 }
        }
    }
    say("Pip", "Clear to land.", pilot)
    stage_clear()
end, "Runway 04")
