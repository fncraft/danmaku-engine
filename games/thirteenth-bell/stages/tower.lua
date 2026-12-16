local c = require("cast")
stage("Hour Tower", function()
    music("music/tower.ogg")
    c.suzu("No stairs. Just thirteen thousand tiny, very angry gears.")

    for i = 1, 3 do
        wave("cog", { x = 360, y = -20, to_y = 170, hold = 275, vy = -155 })
        for _, side in ipairs({-1, 1}) do
            wave(i == 2 and "ink" or "leaf", { x = 360 + side * 385, y = 110,
                to_x = 360 + side * 190, to_y = 260, vx = side * 160, vy = -100 })
        end
        wait(3.2)
    end
    wait_clear()
    c.yura("You brought the receipt. How much time do I owe?")
    c.suzu("By now? Most of November.")
    c.yura("I only wanted to hear her laugh once more. Tonight even the wind started repeating.")
    c.suzu("Let me touch the bell. I can make the sound carry.")
    c.yura("And if your hand slips, who will remember her voice?")
    c.suzu("I heard it too, Yura.")
    c.yura("Then keep the beat. I can't stop these hands alone.")

    boss { name = "Yura", title = "Keeper of the Last Hour", phases = {
        { name = "Escapement", pattern = "escapement", health = 600, seconds = 25 },
        { name = "Borrowed Minute", pattern = "borrowed minute", health = 720, seconds = 30, sway = 90, period = 640 },
        { name = "Thirteen", pattern = "thirteen", health = 880, seconds = 35, bonus = 130000 }
    } }

    c.suzu("Now! On the thirteenth stroke!")
    say("", "The tuning fork touches the bronze. All the little bells in the valley answer.")
    c.yura("That's her laugh. All the way down to the river.")
    c.mio("Loan thirteen, returned in full. I'll waive the late fee.")
    c.beni("Suzu! Your tea's gone cold!")
    c.suzu("Finally.")
    say("", "The next leaf lands in the cup.\nThis one stays.\n\nTHE END", { speed = 24 })
end, "03  /  The thirteenth bell")
