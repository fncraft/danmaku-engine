-- Easy Mode: a complete game written with the short forms. Nothing here
-- gives a pixel rectangle, a portrait path or an angle to work out. Every
-- shortcut has a longer form for full control; see docs/lua/README.md.
game {
    title = "Easy Mode", subtitle = "Everything sets itself up",
    hero = "Suzu", theme = "music/theme.ogg",
}

---------------------------------------------------------------- superpowers
player { lives = 4, bombs = 3 }

-- A five-way spread that closes into a beam while you hold Shift.
weapon { shots = 5, spread = 40, focus_spread = 6 }

on("graze", { every = 25, bombs = 1, points = 2000 }) -- brushing past bullets refills bombs
on("graze", { every = 150, lives = 1 })               -- and, now and then, a life
on("bomb", { shield = 300 })                         -- a bomb also shields you
on("miss", { cancel = true, shield = 360 })          -- being hit clears the screen

---------------------------------------------------------------------- art
-- Pictures are measured and cut into frames for you. motion.png holds four
-- rows of four poses: Suzu, Beni, Mio and Yura.
background("title", "title.png")
animation("player", "motion.png", { frames = 4, rows = 4, row = 1 })
animation("boss.Mio", "motion.png", { frames = 4, rows = 4, row = 3, ticks = 16 })
animation("boss.Yura", "motion.png", { frames = 4, rows = 4, row = 4, ticks = 18 })
animation("enemy.moth", "moth.png", { frames = 3, rows = 3 })

---------------------------------------------------------------- enemies
-- Health and size have defaults. Only the attack is needed.
enemy("moth", { pattern = "spin" })
enemy("big moth", { health = 40, radius = 22, pattern = "pop" })

pattern("spin", function()
    spiral { count = 6 }
end)

pattern("pop", function()
    ring {}
    fan { aimed = true, sprite = "pearl" }
end)

pattern("bloom", function()
    spiral { count = 8, turn = -9, speed = 130, sprite = "blue_orb" }
end)

pattern("lanterns", function()
    ring { count = 12, speed = 110, curve = 20, sprite = "star", every = 0.6 }
    fan { count = 7, spread = 70, aimed = true, speed = 190, sprite = "pearl" }
end)

pattern("downpour", function()
    rain { count = 4, speed = 150, acceleration = 40, sprite = "blue_orb", every = 0.25 }
end)

pattern("moonwheel", function()
    spiral { count = 10, turn = 7, speed = 120, sprite = "pearl" }
    spiral { count = 10, turn = -7, speed = 150, sprite = "star", repeats = 20 }
end)

------------------------------------------------------------------ stage 1
stage("Dusk", { background = "sky.png", music = "music/dusk.ogg", subtitle = "A quiet evening" }, function()
    -- Portraits are found by name in portraits/. Suzu is the hero, so she
    -- stands on the left and everyone else on the right.
    say("Suzu", "The moths are early tonight.")
    say("Mio", "They followed the lamps up from the river.", { speed = 24 })
    say("Suzu", "Then let's light the way back.")

    row("moth", { count = 5 })
    wait(2)
    wave("moth", { x = "left", pattern = "pop" })
    wave("moth", { x = "right", pattern = "pop" })
    wait(1.5)
    wave("big moth")
    wait_clear()

    say("Mio", "You chased off every one of them.")
    boss { name = "Mio", title = "Keeper of the Lamps", phases = {
        { pattern = "bloom", sway = 80 },
        { name = "Lantern Festival", pattern = "lanterns", health = 500 },
    } }
    say("Mio", "All right. The lamps are yours.")
end)

------------------------------------------------------------------ stage 2
stage("Night", { background = "night.png", music = "music/night.ogg", subtitle = "Rain on the rooftops" }, function()
    say("Beni", "Suzu! The rain started falling upwards.", { speed = 50 })
    say("Suzu", "That's not how rain works.")
    say("Beni", "Tell that to Yura.")

    row("moth", { count = 3, pattern = "downpour" })
    wait(3)
    row("big moth", { count = 2, every = 1 })
    wait_clear()

    say("Yura", "Every drop goes back where it came from.", { speed = 20 })
    say("Suzu", "Then I'll go with them.")
    boss { name = "Yura", title = "Weaver of the Rain", phases = {
        { pattern = "downpour", seconds = 20 },
        { name = "Moonwheel", pattern = "moonwheel", health = 700, sway = 120 },
    } }
    say("Yura", "...Fine. The sky can rest tonight.")
    say("Beni", "Tea at my place. It's dry, I promise.")
end)
