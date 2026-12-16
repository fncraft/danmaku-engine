local c = require("cast")
stage("Maple Pass", function()
    music("music/maple.ogg")
    c.suzu("Twelve... thirteen?\nI tuned that bell myself.")
    c.suzu("And the same leaf has landed in my tea three times.")

    for row = 1, 2 do
        for i = 1, 4 do
            local x = 144 * i
            if row == 2 then x = 720 - x end
            wave("leaf", { x = x, y = -24, to_y = 140 + i * 26, hold = 165,
                           vx = 65 * (row * 2 - 3), vy = -125 })
            wait(0.52)
        end
        wait(1.8)
    end
    wait_clear()
    c.beni("Four times. You swallowed the first one.")
    c.suzu("Beni! Quit blowing the whole pass backwards.")
    c.beni("I keep sending autumn down the hill. The tower keeps winding it back up.")
    c.suzu("Then let me through.")
    c.beni("Catch the next leaf and I'll tell you a shortcut!")

    boss { name = "Beni", title = "Courier of the West Wind", phases = {
        { name = "Paper Fan", pattern = "paper fan", health = 440, seconds = 22, sway = 96, period = 630 },
        { name = "Maple Cartwheel", pattern = "maple", health = 610, seconds = 27 }
    } }
    c.suzu("Got it. There's writing on the back.")
    c.beni("A receipt! The tower borrowed a minute from the river. Ask Mio how many times.")
    c.suzu("And the shortcut?")
    c.beni("Jump.")
end, "01  /  The returning leaf")
