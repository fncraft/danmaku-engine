local c = require("cast")
stage("Ink River", function()
    music("music/river.ogg")
    c.suzu("That was a very short cut.\nMy socks are full of minnows.")

    for i = 1, 4 do
        for _, side in ipairs({-1, 1}) do
            wave("ink", { x = 360 + 320 * side, y = -20, to_x = 360 + side * (55 + i * 34),
                          to_y = 145 + 28 * i, hold = 125, vx = side * 155, vy = -80 })
        end
        wait(1.85)
    end
    wait_clear()
    c.mio("Please take a number. The archive is closed until tomorrow.")
    c.suzu("Tomorrow's been cancelled. I have a receipt.")
    c.mio("Ah. Loan thirteen. One minute, renewed every midnight for seven years.")
    c.suzu("Who needs the same minute that badly?")
    c.mio("Someone who trusted me with it. You'll need to break my seal.")

    boss { name = "Mio", title = "Archivist of Lost Sounds", phases = {
        { name = "Carbon Copy", pattern = "carbon copy", health = 640, seconds = 26 },
        { name = "Rain Ledger", pattern = "rain ledger", health = 730, seconds = 32, sway = 125, period = 680 }
    } }
    c.mio("Here. Hold the paper to your ear.")
    c.suzu("A girl laughing... and a little bell. I know that bell.")
    c.mio("Yura's sister made it for her. The minute ends just before they say goodbye.")
    c.suzu("Then I'd better bring my tuning fork.")
end, "02  /  A debt of sixty seconds")
