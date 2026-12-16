-- Small spirits share a family of slow attacks. They stop firing in
-- the bottom third of the screen, so moving beneath them buys space.
enemy("leaf", { health = 10, radius = 15, drops = 2, pattern = "gust" })
enemy("ink", { health = 17, radius = 17, drops = 3, pattern = "ripple" })
enemy("cog", { health = 26, radius = 21, drops = 4, pattern = "teeth" })

pattern("gust", function()
    fan { count = 3, spread = 38, aimed = true, speed = 165, sprite = "star" }
    wait(1.65)
end)
pattern("ripple", function()
    ring { count = 8, speed = 145, sprite = "blue_orb", curve = 9 }
    wait(1.2)
end)
pattern("teeth", function()
    fan { count = 4, spread = 60, speed = 205, sprite = "pearl", aimed = true }
    wait(0.7)
    ring { count = 10, speed = 160, sprite = "star" }
    wait(1)
end)

-- Beni opens and closes her folding fan.
pattern("paper fan", function()
    for i = 0, 6 do
        fan { count = 5 + i, spread = 50 + 16 * i, angle = 72 + 6 * i,
              speed = 172, sprite = "star", radius = 7 }
        wait(0.36)
    end
    wait(0.65)
end)
pattern("maple", function()
    for _, turn in ipairs({ 11, -11 }) do
        ring { count = 7, repeats = 12, turn = turn, curve = turn, speed = 145, sprite = "star" }
        wait(0.18)
        fan { count = 5, spread = 65, aimed = true, speed = 185, sprite = "pearl" }
        wait(0.8)
    end
end)

-- Mio writes in concentric ripples. The pearls arrive between the blue waves.
pattern("carbon copy", function()
    for i = 0, 4 do
        ring { count = 18, speed = 182, angle = 8 * i, sprite = "blue_orb" }
        wait(0.23)
        ring { count = 18, speed = 154, angle = 8 * i + 10, sprite = "pearl" }
        wait(0.54)
    end
    wait(0.6)
end)
pattern("rain ledger", function()
    for i = 1, 8 do
        rain { count = 4, speed = 110, acceleration = 30, sprite = "blue_orb", radius = 5 }
        if i % 2 == 0 then
            fan { count = 5, aimed = true, spread = 54, speed = 195, sprite = "pearl" }
        end
        wait(0.32)
    end
    wait(0.8)
end)

-- Yura's two hands go in opposite directions. Each cycle has a rest.
pattern("escapement", function()
    for i = 0, 11 do
        ring { count = 6, angle = i * 5, speed = 174, sprite = "pearl" }
        ring { count = 4, angle = 45 - i * 9, speed = 210, sprite = "star" }
        wait(0.22)
    end
    wait(0.9)
end)
pattern("borrowed minute", function()
    for i = 0, 5 do
        ring { count = 24, angle = i * 7, curve = 14, speed = 135, sprite = "blue_orb" }
        wait(0.22)
        fan { count = 3, aimed = true, spread = 35, speed = 225, sprite = "star" }
        wait(0.47)
    end
    wait(0.6)
end)
pattern("thirteen", function()
    for i = 1, 13 do
        ring { count = 13, angle = 9 * i, speed = 168, sprite = "pearl" }
        if i % 3 == 0 then
            ring { count = 13, angle = -9 * i, speed = 202, sprite = "star" }
        end
        wait(0.3)
    end
    wait(1.1)
end)
